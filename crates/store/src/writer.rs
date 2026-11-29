//! The single writer. One task owns the only writing connection and takes jobs from a
//! bounded queue. Messages that are waiting together commit in one short transaction, and
//! each sender hears back only after that commit.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::{Duration, UNIX_EPOCH};

use mailroom_api::{Id, InboxName, MessageSummary, Timestamp};
use mailroom_mail::{Ingest, Mail, merge_tags};
use sqlx::sqlite::SqliteConnection;
use sqlx::{AssertSqlSafe, Connection as _, Row as _};
use tokio::sync::{OwnedSemaphorePermit, mpsc, oneshot};

use crate::query::{AddressesRef, inbox_token};
use crate::{Committed, Envelope, IngestedMessage, Purged, Result, Retention, StoreError, Tuning};

#[path = "checks.rs"]
mod checks;
#[path = "mutate.rs"]
mod mutate;
pub use mutate::{InboxChange, Select};
#[path = "tagging.rs"]
mod tagging;
pub(crate) use tagging::releases;

#[path = "settings.rs"]
mod settings;
pub(crate) use settings::ChaosMap;

/// Index data FTS5 holds in memory before it writes a segment. A full batch of text-heavy
/// mail stays below it, so a commit writes one segment.
const FTS_HASH_BYTES: i64 = 4 * 1024 * 1024;

/// Gives up to 256 free pages (1 MiB) back to the file system, which takes 20 to 60 ms.
/// The writer repeats it while no job is waiting, so mail never waits longer than one step.
const VACUUM: &str = "PRAGMA incremental_vacuum(256)";

const CHECKPOINT: &str = "PRAGMA wal_checkpoint(PASSIVE)";

/// The rows of one message. The later statements find the row the first one made. The
/// extraction row is only written when the last bind is true.
const INSERT_MESSAGE: &str = "\
    INSERT INTO messages (id, inbox_id, received_at, size, attachment_count, link_count, \
    code_count, has_html) VALUES (?, ?, ?, ?, ?, ?, ?, ?); \
    INSERT INTO message_text (message, date, message_id, subject, addresses, snippet, \
    mail_from, rcpt_to, smtp_username, client_addr, helo, parse_error) \
    VALUES ((SELECT max(rowid) FROM messages), ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?); \
    INSERT INTO search (rowid, inbox, subject, sender, recipients, cc, bcc, body, html_text, \
    headers) VALUES ((SELECT max(rowid) FROM messages), ?, ?, ?, ?, ?, ?, ?, ?, ?); \
    INSERT INTO raw (message, zstd) VALUES ((SELECT max(rowid) FROM messages), ?); \
    INSERT INTO message_extract (message, links, codes, primary_link, primary_code) \
    SELECT (SELECT max(rowid) FROM messages), ?, ?, ?, ? WHERE ?; ";

/// Messages one round trip to the connection's thread inserts. Each round trip costs the
/// writer about 50 µs of waiting, which is a twentieth of its time per message.
const INSERT_CHUNK: usize = 8;

type Insert<'q> = sqlx::query::Query<'q, sqlx::Sqlite, sqlx::sqlite::SqliteArguments>;

pub(crate) enum Job {
    Commit(Box<CommitJob>),
    Retain {
        now: Timestamp,
        reply: oneshot::Sender<Result<RetainStep>>,
    },
    SetRetention {
        inbox: InboxName,
        retention: Retention,
        now: Timestamp,
        reply: oneshot::Sender<Result<()>>,
    },
    Mutate {
        mutation: mutate::Mutation,
        reply: oneshot::Sender<Result<mutate::Mutated>>,
    },
    Tags(tagging::TagJob),
    SaveCheck {
        save: checks::SaveCheck,
        reply: oneshot::Sender<Result<()>>,
    },
    PatchInbox {
        inbox: InboxName,
        patch: mailroom_api::InboxPatch,
        now: Timestamp,
        reply: oneshot::Sender<Result<settings::Patched>>,
    },
    Close(oneshot::Sender<()>),
}

pub(crate) struct CommitJob {
    pub message: Prepared,
    pub reply: oneshot::Sender<Result<Committed>>,
    /// The message's share of the ingest queue's byte budget, given back after the commit.
    pub permit: OwnedSemaphorePermit,
}

/// One retention transaction: what it deleted and whether an inbox has more to delete.
pub(crate) struct RetainStep {
    pub purged: Vec<Purged>,
    pub more: bool,
}

/// A message parsed and compressed, which is all the work that does not need the writer.
pub(crate) struct Prepared {
    inbox: InboxName,
    received_at: Timestamp,
    envelope: Envelope,
    smtp_username: Option<String>,
    client_addr: Option<SocketAddr>,
    helo: Option<String>,
    size: u32,
    zstd: Vec<u8>,
    parsed: Ingest,
}

impl Prepared {
    pub fn new(message: IngestedMessage, zstd_level: i32) -> Result<Self> {
        let parsed = Mail::parse(&message.raw).ingest(&message.envelope.rcpt_to);
        Ok(Self {
            zstd: zstd::bulk::compress(&message.raw, zstd_level)?,
            size: u32::try_from(message.raw.len()).unwrap_or(u32::MAX),
            // An X-Inbox header wins over the inbox of the session.
            inbox: parsed.x_inbox.clone().unwrap_or(message.inbox),
            received_at: message.received_at,
            envelope: message.envelope,
            smtp_username: message.smtp_username,
            client_addr: message.client_addr,
            helo: message.helo,
            parsed,
        })
    }
}

/// An inbox row as the writer keeps it in memory. The writer is the only one who changes
/// inboxes, so this copy is always current.
#[derive(Debug, Clone)]
struct Inbox {
    id: i64,
    max_messages: Option<u32>,
    max_age_hours: Option<u32>,
    plus_address_tags: bool,
    total: u32,
    unread: u32,
    latest_at: Option<i64>,
    /// The tag rules, in the order they run.
    rules: Vec<tagging::CompiledRule>,
}

/// A message to delete, as retention reads it.
struct Victim {
    rowid: i64,
    id: Id,
    read: bool,
}

pub(crate) struct Writer {
    conn: SqliteConnection,
    inboxes: HashMap<InboxName, Inbox>,
    /// The newest id handed out, so ids keep rising across restarts and clock steps.
    last_id: ulid::Ulid,
    tuning: Tuning,
    /// Commits since the last retention pass. Zero means the store is idle.
    commits_since_retain: u64,
    /// The chaos triggers of every inbox that has one on, shared with the readers.
    chaos: ChaosMap,
}

impl Writer {
    pub async fn new(mut conn: SqliteConnection, tuning: Tuning) -> Result<Self> {
        let newest: Option<Vec<u8>> = sqlx::query_scalar("SELECT max(id) FROM messages")
            .fetch_one(&mut conn)
            .await?;
        let last_id = match newest {
            Some(bytes) => crate::query::id(&bytes)?.as_ulid(),
            None => ulid::Ulid::nil(),
        };
        // FTS5 keeps these in the database, so they are set on every start.
        for (option, value) in [
            ("automerge", i64::from(tuning.fts_automerge)),
            ("deletemerge", i64::from(tuning.fts_deletemerge)),
            ("hashsize", FTS_HASH_BYTES),
        ] {
            sqlx::query("INSERT INTO search (search, rank) VALUES (?, ?)")
                .bind(option)
                .bind(value)
                .execute(&mut conn)
                .await?;
        }
        let mut writer = Self {
            conn,
            inboxes: HashMap::new(),
            last_id,
            tuning,
            commits_since_retain: 0,
            chaos: ChaosMap::default(),
        };
        writer.load_inboxes().await?;
        writer.load_chaos().await?;
        Ok(writer)
    }

    /// The chaos triggers this writer keeps current.
    pub fn chaos(&self) -> ChaosMap {
        self.chaos.clone()
    }

    /// Serves jobs until [`Job::Close`], then closes the connection, which checkpoints the
    /// write-ahead log.
    pub async fn run(mut self, mut jobs: mpsc::Receiver<Job>) {
        // A job that was taken off the queue while a batch was collected.
        let mut held = None;
        let closed = loop {
            let job = match held.take() {
                Some(job) => job,
                None => match jobs.recv().await {
                    Some(job) => job,
                    None => break None,
                },
            };
            match job {
                Job::Commit(first) => {
                    // Everything already queued behind the first message commits with it.
                    let mut batch = vec![*first];
                    while batch.len() < self.tuning.max_batch {
                        match jobs.try_recv() {
                            Ok(Job::Commit(job)) => batch.push(*job),
                            Ok(other) => {
                                held = Some(other);
                                break;
                            }
                            Err(_) => break,
                        }
                    }
                    self.commit_batch(batch).await;
                }
                Job::Retain { now, reply } => {
                    let idle = std::mem::take(&mut self.commits_since_retain) == 0;
                    let step = self.retain(now).await;
                    if step.is_err() {
                        // A rolled back purge leaves the counts in memory too low.
                        if let Err(reload) = self.load_inboxes().await {
                            tracing::error!("reloading inboxes failed: {reload}");
                        }
                    }
                    let settled = matches!(&step, Ok(step) if step.purged.is_empty());
                    let _ = reply.send(step);
                    // No mail since the last pass and nothing left to delete: the file
                    // can shrink.
                    if idle
                        && settled
                        && let Err(error) = self.vacuum_while_idle(&jobs).await
                    {
                        tracing::warn!("vacuum failed: {error}");
                    }
                }
                Job::SetRetention {
                    inbox,
                    retention,
                    now,
                    reply,
                } => {
                    let _ = reply.send(self.set_retention(inbox, retention, now).await);
                }
                Job::Mutate { mutation, reply } => {
                    let _ = reply.send(self.mutate(mutation).await);
                }
                Job::Tags(job) => self.tag_job(job).await,
                Job::SaveCheck { save, reply } => {
                    let _ = reply.send(self.save_check(save).await);
                }
                Job::PatchInbox {
                    inbox,
                    patch,
                    now,
                    reply,
                } => {
                    let _ = reply.send(self.patch_inbox(inbox, patch, now).await);
                }
                Job::Close(reply) => break Some(reply),
            }
        };
        if let Err(error) = self.conn.close().await {
            tracing::warn!("closing the database failed: {error}");
        }
        if let Some(reply) = closed {
            let _ = reply.send(());
        }
    }

    async fn load_inboxes(&mut self) -> Result<()> {
        let rows = sqlx::query(
            "SELECT id, name, max_messages, max_age_hours, plus_address_tags, total, unread, \
             latest_at FROM inboxes",
        )
        .fetch_all(&mut self.conn)
        .await?;
        let mut rules = tagging::load_rules(&mut self.conn).await?;
        self.inboxes.clear();
        for row in rows {
            let id: i64 = row.try_get("id")?;
            let name: String = row.try_get("name")?;
            let Some(name) = InboxName::normalize(&name) else {
                continue;
            };
            self.inboxes.insert(
                name,
                Inbox {
                    id,
                    max_messages: row.try_get("max_messages")?,
                    max_age_hours: row.try_get("max_age_hours")?,
                    plus_address_tags: row.try_get("plus_address_tags")?,
                    total: row.try_get("total")?,
                    unread: row.try_get("unread")?,
                    latest_at: row.try_get("latest_at")?,
                    rules: rules.remove(&id).unwrap_or_default(),
                },
            );
        }
        Ok(())
    }

    async fn commit_batch(&mut self, batch: Vec<CommitJob>) {
        let (messages, replies): (Vec<Prepared>, Vec<_>) = batch
            .into_iter()
            .map(|job| (job.message, (job.reply, job.permit)))
            .unzip();
        match self.write_batch(messages).await {
            Ok(committed) => {
                self.commits_since_retain += committed.len() as u64;
                for (committed, (reply, _permit)) in committed.into_iter().zip(replies) {
                    let _ = reply.send(Ok(committed));
                }
            }
            Err(error) => {
                // The transaction rolled back, so the counts in memory may be ahead.
                if let Err(reload) = self.load_inboxes().await {
                    tracing::error!("reloading inboxes failed: {reload}");
                }
                tracing::error!("a commit of {} messages failed: {error}", replies.len());
                let message = error.to_string();
                for (reply, _permit) in replies {
                    let _ = reply.send(Err(StoreError::Database(message.clone())));
                }
            }
        }
    }

    /// Stores the messages in one transaction and keeps each inbox they go to within its
    /// count cap.
    async fn write_batch(&mut self, messages: Vec<Prepared>) -> Result<Vec<Committed>> {
        let mut tx = self.conn.begin_with("BEGIN IMMEDIATE").await?;
        // How many messages each inbox gets, and which inboxes are new.
        let mut incoming: HashMap<InboxName, u32> = HashMap::new();
        let mut created: Vec<InboxName> = Vec::new();
        for message in &messages {
            if !self.inboxes.contains_key(&message.inbox) {
                let inbox = create_inbox(&mut tx, &message.inbox, message.received_at).await?;
                self.inboxes.insert(message.inbox.clone(), inbox);
                created.push(message.inbox.clone());
            }
            *incoming.entry(message.inbox.clone()).or_default() += 1;
        }

        // Room is made before the new mail goes in. A delete makes the search index write
        // out what it holds in memory, and at this point that is nothing.
        let mut deleted: HashMap<InboxName, Vec<Id>> = HashMap::new();
        for (name, count) in &incoming {
            let inbox = self.inboxes.get_mut(name).expect("created above");
            let over = inbox
                .max_messages
                .map_or(0, |max| (inbox.total + count).saturating_sub(max));
            let limit = over.min(inbox.total).min(self.tuning.purge_batch);
            let victims = oldest(&mut tx, inbox.id, limit).await?;
            deleted.insert(name.clone(), purge(&mut tx, inbox, victims).await?);
        }

        let mut rows: Vec<Row> = Vec::with_capacity(messages.len());
        for message in messages {
            let inbox = self.inboxes.get_mut(&message.inbox).expect("created above");
            self.last_id = next_id(self.last_id, message.received_at);
            let plus_tags = match inbox.plus_address_tags {
                true => &message.parsed.plus_tags[..],
                false => &[],
            };
            inbox.total += 1;
            inbox.unread += 1;
            inbox.latest_at = inbox.latest_at.max(Some(message.received_at.as_millis()));
            rows.push(Row {
                id: Id::from_ulid(self.last_id),
                inbox_id: inbox.id,
                tags: merge_tags([plus_tags, &message.parsed.header_tags]),
                message,
            });
        }
        insert_messages(&mut tx, &rows).await?;
        tagging::apply_rules(&mut tx, &self.inboxes, &mut rows).await?;
        let mut stored: Vec<(MessageSummary, bool)> = Vec::with_capacity(rows.len());
        for row in rows {
            let summary = row.into_summary();
            // The first message of a new inbox reports that it created it.
            let first = created.iter().position(|name| name == &summary.inbox);
            stored.push((summary, first.map(|at| created.swap_remove(at)).is_some()));
        }

        for name in incoming.keys() {
            let inbox = self.inboxes.get_mut(name).expect("created above");
            // Only a cap smaller than what this commit brought is still exceeded here.
            let over = inbox
                .max_messages
                .map_or(0, |max| inbox.total.saturating_sub(max));
            let victims = oldest(&mut tx, inbox.id, over.min(self.tuning.purge_batch)).await?;
            let ids = purge(&mut tx, inbox, victims).await?;
            deleted.entry(name.clone()).or_default().extend(ids);
        }
        let touched = incoming.keys().map(|name| &self.inboxes[name]);
        save_counts(&mut tx, touched).await?;
        tx.commit().await?;

        let mut committed: Vec<Committed> = stored
            .into_iter()
            .map(|(summary, inbox_created)| {
                let inbox = &self.inboxes[&summary.inbox];
                Committed {
                    total: inbox.total,
                    unread: inbox.unread,
                    summary,
                    inbox_created,
                    deleted: Vec::new(),
                }
            })
            .collect();
        // The last message of each inbox reports what retention removed.
        for entry in committed.iter_mut().rev() {
            if let Some(ids) = deleted.remove(&entry.summary.inbox) {
                entry.deleted = ids;
            }
        }
        Ok(committed)
    }

    /// One retention transaction over every inbox: the count cap, then the age cap.
    async fn retain(&mut self, now: Timestamp) -> Result<RetainStep> {
        let mut step = RetainStep {
            purged: Vec::new(),
            more: false,
        };
        let mut tx = self.conn.begin_with("BEGIN IMMEDIATE").await?;
        for (name, inbox) in &mut self.inboxes {
            let over = inbox
                .max_messages
                .map_or(0, |max| inbox.total.saturating_sub(max));
            let batch = self.tuning.purge_batch;
            let mut victims = oldest(&mut tx, inbox.id, over.min(batch)).await?;
            if let Some(hours) = inbox.max_age_hours {
                let cutoff = now.as_millis() - i64::from(hours) * 3_600_000;
                let room = batch - victims.len() as u32;
                let known: Vec<i64> = victims.iter().map(|victim| victim.rowid).collect();
                let expired = expired(&mut tx, inbox.id, cutoff, room + known.len() as u32).await?;
                victims.extend(
                    expired
                        .into_iter()
                        .filter(|victim| !known.contains(&victim.rowid))
                        .take(room as usize),
                );
            }
            if victims.is_empty() {
                continue;
            }
            step.more |= victims.len() as u32 >= batch;
            let ids = purge(&mut tx, inbox, victims).await?;
            step.purged.push(Purged {
                inbox: name.clone(),
                ids,
                total: inbox.total,
                unread: inbox.unread,
            });
        }
        let touched = step
            .purged
            .iter()
            .map(|purged| &self.inboxes[&purged.inbox]);
        save_counts(&mut tx, touched).await?;
        tx.commit().await?;
        Ok(step)
    }

    /// Hands the pages deleted mail left free back to the file system, a step at a time,
    /// until none is left or a job arrives.
    async fn vacuum_while_idle(&mut self, jobs: &mpsc::Receiver<Job>) -> Result<()> {
        let mut steps = 0u32;
        while jobs.is_empty() {
            let free: i64 = sqlx::query_scalar("PRAGMA freelist_count")
                .fetch_one(&mut self.conn)
                .await?;
            if free == 0 {
                break;
            }
            sqlx::query(VACUUM).execute(&mut self.conn).await?;
            steps += 1;
            // The file only shrinks when the log is checkpointed, so that happens every
            // 4 MiB rather than whenever the log fills up.
            if steps.is_multiple_of(16) {
                sqlx::query(CHECKPOINT).execute(&mut self.conn).await?;
            }
        }
        if !steps.is_multiple_of(16) {
            sqlx::query(CHECKPOINT).execute(&mut self.conn).await?;
        }
        Ok(())
    }

    async fn set_retention(
        &mut self,
        name: InboxName,
        retention: Retention,
        now: Timestamp,
    ) -> Result<()> {
        let mut tx = self.conn.begin_with("BEGIN IMMEDIATE").await?;
        let mut inbox = match self.inboxes.get(&name) {
            Some(inbox) => inbox.clone(),
            None => create_inbox(&mut tx, &name, now).await?,
        };
        inbox.max_messages = retention.max_messages;
        inbox.max_age_hours = retention.max_age_hours;
        sqlx::query("UPDATE inboxes SET max_messages = ?, max_age_hours = ? WHERE id = ?")
            .bind(inbox.max_messages)
            .bind(inbox.max_age_hours)
            .bind(inbox.id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        self.inboxes.insert(name, inbox);
        Ok(())
    }
}

/// A new id for a message received at `at`, above `last`. Ids sort by arrival: a new
/// millisecond starts a fresh random id, and within one millisecond, or when the clock went
/// back, the last id is counted up.
fn next_id(last: ulid::Ulid, at: Timestamp) -> ulid::Ulid {
    let millis = at.as_millis().max(0) as u64;
    if millis > last.timestamp_ms() {
        return ulid::Ulid::from_datetime(UNIX_EPOCH + Duration::from_millis(millis));
    }
    // 80 random bits do not run out by counting.
    last.increment().unwrap_or(last)
}

/// Creates an inbox with the default settings.
async fn create_inbox(
    conn: &mut SqliteConnection,
    name: &InboxName,
    created_at: Timestamp,
) -> Result<Inbox> {
    let row = sqlx::query(
        "INSERT INTO inboxes (name, created_at) VALUES (?, ?) \
         RETURNING id, max_messages, max_age_hours, plus_address_tags",
    )
    .bind(name.as_str())
    .bind(created_at.as_millis())
    .fetch_one(conn)
    .await?;
    Ok(Inbox {
        id: row.try_get("id")?,
        max_messages: row.try_get("max_messages")?,
        max_age_hours: row.try_get("max_age_hours")?,
        plus_address_tags: row.try_get("plus_address_tags")?,
        total: 0,
        unread: 0,
        latest_at: None,
        rules: Vec::new(),
    })
}

/// A message with what the writer decided for it: its id, its inbox row and its tags.
struct Row {
    id: Id,
    inbox_id: i64,
    tags: Vec<String>,
    message: Prepared,
}

impl Row {
    /// Adds the values of one [`INSERT_MESSAGE`] to a query.
    fn bind<'q>(&'q self, query: Insert<'q>) -> Result<Insert<'q>> {
        let (message, parsed) = (&self.message, &self.message.parsed);
        let addresses = AddressesRef {
            from: parsed.from.as_ref(),
            to: &parsed.to,
            cc: &parsed.cc,
            bcc: &parsed.bcc,
            reply_to: &parsed.reply_to,
        };
        let rcpt_to = serde_json::to_string(&message.envelope.rcpt_to);
        let extracted = &parsed.extracted;
        let links = serde_json::to_string(&extracted.links).map_err(StoreError::database)?;
        let codes = serde_json::to_string(&extracted.codes).map_err(StoreError::database)?;
        let query = query
            .bind(self.id.as_ulid().to_bytes().to_vec())
            .bind(self.inbox_id)
            .bind(message.received_at.as_millis())
            .bind(message.size)
            .bind(parsed.attachment_count)
            .bind(extracted.links.len() as u32)
            .bind(extracted.codes.len() as u32)
            .bind(parsed.has_html)
            .bind(parsed.date.map(Timestamp::as_millis))
            .bind(parsed.message_id.as_deref())
            .bind(&parsed.subject)
            .bind(serde_json::to_string(&addresses).map_err(StoreError::database)?)
            .bind(&parsed.snippet)
            .bind(&message.envelope.mail_from)
            .bind(rcpt_to.map_err(StoreError::database)?)
            .bind(message.smtp_username.as_deref())
            .bind(message.client_addr.map(|addr| addr.to_string()))
            .bind(message.helo.as_deref())
            .bind(parsed.parse_error.map(|error| error.code()));
        Ok(bind_search(query, self.inbox_id, parsed)
            .bind(&message.zstd[..])
            .bind(links)
            .bind(codes)
            .bind(extracted.primary_link())
            .bind(extracted.primary_code())
            .bind(!extracted.links.is_empty() || !extracted.codes.is_empty()))
    }

    fn into_summary(self) -> MessageSummary {
        let parsed = self.message.parsed;
        MessageSummary {
            id: self.id,
            inbox: self.message.inbox,
            received_at: self.message.received_at,
            date: parsed.date,
            message_id: parsed.message_id,
            from: parsed.from,
            to: parsed.to,
            cc: parsed.cc,
            bcc: parsed.bcc,
            reply_to: parsed.reply_to,
            subject: parsed.subject,
            snippet: parsed.snippet,
            size: self.message.size,
            attachment_count: parsed.attachment_count,
            link_count: parsed.extracted.links.len() as u32,
            code_count: parsed.extracted.codes.len() as u32,
            has_html: parsed.has_html,
            read: false,
            tags: self.tags,
        }
    }
}

/// Inserts the summary, the search text, the raw bytes and the tags of each message, up to
/// [`INSERT_CHUNK`] messages per round trip to the connection's thread.
async fn insert_messages(conn: &mut SqliteConnection, mut rows: &[Row]) -> Result<()> {
    while !rows.is_empty() {
        // A chunk ends with the first message that has tags, so its tags can follow it.
        let most = rows.len().min(INSERT_CHUNK);
        let tagged = rows[..most].iter().position(|row| !row.tags.is_empty());
        let (chunk, rest) = rows.split_at(tagged.map_or(most, |at| at + 1));
        let mut query = sqlx::query(AssertSqlSafe(INSERT_MESSAGE.repeat(chunk.len())));
        for row in chunk {
            query = row.bind(query)?;
        }
        query.execute(&mut *conn).await?;
        let tags = chunk.last().map_or(&[][..], |last| &last.tags[..]);
        for (position, tag) in tags.iter().enumerate() {
            sqlx::query(
                "INSERT INTO message_tags (message, position, tag) \
                 VALUES ((SELECT max(rowid) FROM messages), ?, ?)",
            )
            .bind(position as u32)
            .bind(tag)
            .execute(&mut *conn)
            .await?;
        }
        rows = rest;
    }
    Ok(())
}

/// Adds the nine `search` columns after the rowid, in table order.
fn bind_search<'q>(query: Insert<'q>, inbox_id: i64, parsed: &'q Ingest) -> Insert<'q> {
    query
        .bind(inbox_token(inbox_id))
        .bind(&parsed.subject)
        .bind(parsed.from.as_ref().map(address_text).unwrap_or_default())
        .bind(addresses_text(&parsed.to))
        .bind(addresses_text(&parsed.cc))
        .bind(addresses_text(&parsed.bcc))
        .bind(&parsed.text)
        .bind(&parsed.html_text)
        .bind(&parsed.headers)
}

/// Bump when what [`Ingest`] puts into the search columns changes. A database with a lower
/// `user_version` has its search rows rebuilt from the raw messages on start.
/// 1: trace headers left out of `headers`.
const SEARCH_VERSION: i64 = 1;

/// Messages one transaction of the rebuild parses and writes.
const REINDEX_BATCH: i64 = 500;

/// Rebuilds every search row from its raw message when the index is older than
/// [`SEARCH_VERSION`]. Runs once, on start, before the writer takes jobs.
pub(crate) async fn reindex_search(conn: &mut SqliteConnection) -> Result<()> {
    let version: i64 = sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(&mut *conn)
        .await?;
    if version >= SEARCH_VERSION {
        return Ok(());
    }
    let started = std::time::Instant::now();
    let mut after = 0_i64;
    let mut count = 0_usize;
    loop {
        let rows = sqlx::query(
            "SELECT messages.rowid, messages.inbox_id, raw.zstd, message_text.rcpt_to \
             FROM messages JOIN raw ON raw.message = messages.rowid \
             JOIN message_text ON message_text.message = messages.rowid \
             WHERE messages.rowid > ? ORDER BY messages.rowid LIMIT ?",
        )
        .bind(after)
        .bind(REINDEX_BATCH)
        .fetch_all(&mut *conn)
        .await?;
        let Some(last) = rows.last() else { break };
        after = last.get(0);

        let mut parsed = Vec::with_capacity(rows.len());
        for row in &rows {
            let raw = zstd::decode_all(row.get::<&[u8], _>(2))?;
            let rcpt_to: Vec<String> =
                serde_json::from_str(row.get(3)).map_err(StoreError::database)?;
            let ingest = Mail::parse(&raw).ingest(&rcpt_to);
            parsed.push((row.get::<i64, _>(0), row.get::<i64, _>(1), ingest));
        }

        let mut tx = conn.begin().await?;
        for (rowid, inbox_id, ingest) in &parsed {
            sqlx::query("DELETE FROM search WHERE rowid = ?")
                .bind(rowid)
                .execute(&mut *tx)
                .await?;
            let insert = sqlx::query(
                "INSERT INTO search (rowid, inbox, subject, sender, recipients, cc, bcc, body, \
                 html_text, headers) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(rowid);
            bind_search(insert, *inbox_id, ingest)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        count += parsed.len();
    }
    sqlx::query(AssertSqlSafe(format!(
        "PRAGMA user_version = {SEARCH_VERSION}"
    )))
    .execute(&mut *conn)
    .await?;
    if count > 0 {
        tracing::info!(
            "rebuilt the search index for {count} messages in {:.1?}",
            started.elapsed()
        );
    }
    Ok(())
}

fn address_text(address: &mailroom_api::Address) -> String {
    match &address.name {
        Some(name) => format!("{name} {}", address.address),
        None => address.address.clone(),
    }
}

fn addresses_text(addresses: &[mailroom_api::Address]) -> String {
    addresses
        .iter()
        .map(address_text)
        .collect::<Vec<_>>()
        .join("\n")
}

/// The `limit` oldest messages of an inbox.
async fn oldest(conn: &mut SqliteConnection, inbox_id: i64, limit: u32) -> Result<Vec<Victim>> {
    if limit == 0 {
        return Ok(Vec::new());
    }
    let rows = sqlx::query(
        "SELECT rowid, id, read FROM messages WHERE inbox_id = ? ORDER BY rowid LIMIT ?",
    )
    .bind(inbox_id)
    .bind(limit)
    .fetch_all(conn)
    .await?;
    rows.iter().map(victim).collect()
}

/// The oldest messages of an inbox received before `cutoff`, at most `limit`. Rowids follow
/// arrival, so the scan stops at the first message that is young enough.
async fn expired(
    conn: &mut SqliteConnection,
    inbox_id: i64,
    cutoff: i64,
    limit: u32,
) -> Result<Vec<Victim>> {
    let rows = sqlx::query(
        "SELECT rowid, id, read, received_at FROM messages WHERE inbox_id = ? ORDER BY rowid LIMIT ?",
    )
    .bind(inbox_id)
    .bind(limit)
    .fetch_all(conn)
    .await?;
    let mut victims = Vec::new();
    for row in &rows {
        if row.try_get::<i64, _>("received_at")? >= cutoff {
            break;
        }
        victims.push(victim(row)?);
    }
    Ok(victims)
}

fn victim(row: &sqlx::sqlite::SqliteRow) -> Result<Victim> {
    Ok(Victim {
        rowid: row.try_get("rowid")?,
        id: crate::query::id(row.try_get("id")?)?,
        read: row.try_get("read")?,
    })
}

/// Deletes messages with their search rows, raw bytes, tags, releases and checks, and takes them off the
/// inbox's counts. The caller saves the counts.
async fn purge(
    conn: &mut SqliteConnection,
    inbox: &mut Inbox,
    victims: Vec<Victim>,
) -> Result<Vec<Id>> {
    if victims.is_empty() {
        return Ok(Vec::new());
    }
    let rowids: Vec<i64> = victims.iter().map(|victim| victim.rowid).collect();
    let rowids = serde_json::to_string(&rowids).map_err(StoreError::database)?;
    // Eight statements in one round trip to the connection's thread. Each takes the list.
    sqlx::query(
        "DELETE FROM messages WHERE rowid IN (SELECT value FROM json_each(?)); \
         DELETE FROM message_text WHERE message IN (SELECT value FROM json_each(?)); \
         DELETE FROM search WHERE rowid IN (SELECT value FROM json_each(?)); \
         DELETE FROM raw WHERE message IN (SELECT value FROM json_each(?)); \
         DELETE FROM message_tags WHERE message IN (SELECT value FROM json_each(?)); \
         DELETE FROM message_extract WHERE message IN (SELECT value FROM json_each(?)); \
         DELETE FROM message_releases WHERE message IN (SELECT value FROM json_each(?)); \
         DELETE FROM message_checks WHERE message IN (SELECT value FROM json_each(?))",
    )
    .bind(&rowids)
    .bind(&rowids)
    .bind(&rowids)
    .bind(&rowids)
    .bind(&rowids)
    .bind(&rowids)
    .bind(&rowids)
    .bind(&rowids)
    .execute(&mut *conn)
    .await?;
    let unread = victims.iter().filter(|victim| !victim.read).count() as u32;
    inbox.total = inbox.total.saturating_sub(victims.len() as u32);
    inbox.unread = inbox.unread.saturating_sub(unread);
    if inbox.total == 0 {
        inbox.latest_at = None;
    }
    Ok(victims.into_iter().map(|victim| victim.id).collect())
}

/// Writes the counters of the given inboxes back, all in one statement.
async fn save_counts<'a>(
    conn: &mut SqliteConnection,
    inboxes: impl IntoIterator<Item = &'a Inbox>,
) -> Result<()> {
    let counts: Vec<(i64, u32, u32, Option<i64>)> = inboxes
        .into_iter()
        .map(|inbox| (inbox.id, inbox.total, inbox.unread, inbox.latest_at))
        .collect();
    if counts.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "UPDATE inboxes SET total = value ->> 1, unread = value ->> 2, latest_at = value ->> 3 \
         FROM json_each(?) WHERE inboxes.id = value ->> 0",
    )
    .bind(serde_json::to_string(&counts).map_err(StoreError::database)?)
    .execute(conn)
    .await?;
    Ok(())
}
