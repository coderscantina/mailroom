//! Tags, tag rules and releases (mail model, "Tags" and "Release"). Rules run at ingest in
//! the commit's transaction, compiled by the same search compiler lists use, so a rule
//! matches exactly what a search for its query would find. Manual tag changes, rule changes
//! and release records run on the writer like every other write. A child module of
//! `writer`, which owns the connection and the inboxes.

use std::collections::HashMap;

use jiff::tz::TimeZone;
use mailroom_api::{Id, InboxName, Release, Rule, TagCount, Timestamp};
use mailroom_mail::search::Query;
use mailroom_mail::{MAX_TAGS, merge_tags};
use sqlx::sqlite::SqliteConnection;
use sqlx::{AssertSqlSafe, Connection as _, Row as _};
use tokio::sync::oneshot;

use super::mutate::{Selection, select};
use super::{Inbox, Job, Row, Writer, create_inbox};
use crate::query::{Context, Filter};
use crate::{InboxChange, Result, Select, Store, StoreError};

/// A rule as the writer keeps it: the query parsed once, when the rule is saved or loaded.
#[derive(Debug, Clone)]
pub(crate) struct CompiledRule {
    q: String,
    query: Query,
    tags: Vec<String>,
}

impl CompiledRule {
    fn new(q: String, tags: Vec<String>) -> Result<Self> {
        Ok(Self {
            query: mailroom_mail::search::parse(&q)?,
            q,
            tags,
        })
    }
}

/// The writer jobs of this module.
#[derive(Debug)]
pub(crate) enum TagJob {
    SetTags {
        selection: Selection,
        add: Vec<String>,
        remove: Vec<String>,
        reply: oneshot::Sender<Result<Vec<InboxChange>>>,
    },
    SetRules {
        inbox: InboxName,
        rules: Vec<CompiledRule>,
        now: Timestamp,
        reply: oneshot::Sender<Result<bool>>,
    },
    Release {
        message: Id,
        release: Release,
        reply: oneshot::Sender<Result<bool>>,
    },
}

impl Store {
    /// Tags with how many messages carry them, sorted by name, in `inbox` when given.
    pub async fn tags(&self, inbox: Option<&InboxName>) -> Result<Vec<TagCount>> {
        let rows: Vec<(String, u32)> = match inbox {
            Some(inbox) => {
                sqlx::query_as(
                    "SELECT t.tag, count(*) FROM message_tags t \
                     JOIN messages m ON m.rowid = t.message \
                     WHERE m.inbox_id = (SELECT id FROM inboxes WHERE name = ?) \
                     GROUP BY t.tag ORDER BY t.tag",
                )
                .bind(inbox.as_str())
                .fetch_all(&self.inner.read)
                .await?
            }
            None => {
                sqlx::query_as("SELECT tag, count(*) FROM message_tags GROUP BY tag ORDER BY tag")
                    .fetch_all(&self.inner.read)
                    .await?
            }
        };
        Ok(rows
            .into_iter()
            .map(|(name, count)| TagCount { name, count })
            .collect())
    }

    /// Adds and removes tags. Removing goes first, and added tags go to the end. Returns
    /// the messages whose tags changed, one entry per inbox. Fails with
    /// [`StoreError::TooManyTags`], changing nothing, when a message would end up with more
    /// than 32. The names must be normalized.
    pub async fn set_tags(
        &self,
        select: Select,
        add: Vec<String>,
        remove: Vec<String>,
    ) -> Result<Vec<InboxChange>> {
        let selection = Selection::try_from(select)?;
        let (reply, done) = oneshot::channel();
        self.send(Job::Tags(TagJob::SetTags {
            selection,
            add,
            remove,
            reply,
        }))
        .await?;
        done.await.map_err(|_| StoreError::Closed)?
    }

    /// The rules of an inbox in the order they run. `None` for an unknown inbox.
    pub async fn rules(&self, inbox: &InboxName) -> Result<Option<Vec<Rule>>> {
        let rows = sqlx::query(
            "SELECT r.q, r.tags FROM inboxes i LEFT JOIN inbox_rules r ON r.inbox_id = i.id \
             WHERE i.name = ? ORDER BY r.position",
        )
        .bind(inbox.as_str())
        .fetch_all(&self.inner.read)
        .await?;
        if rows.is_empty() {
            return Ok(None);
        }
        let mut rules = Vec::with_capacity(rows.len());
        for row in &rows {
            let (Some(q), Some(tags)) = (
                row.try_get::<Option<String>, _>("q")?,
                row.try_get::<Option<String>, _>("tags")?,
            ) else {
                continue;
            };
            let tags = serde_json::from_str(&tags).map_err(StoreError::database)?;
            rules.push(Rule { q, tags });
        }
        Ok(Some(rules))
    }

    /// Replaces the rules of an inbox, creating it when it does not exist. They apply from
    /// the next commit and never retag stored mail. Returns whether the inbox was created.
    /// Tag names must be normalized; a query that does not parse is
    /// [`StoreError::InvalidQuery`].
    pub async fn set_rules(
        &self,
        inbox: &InboxName,
        rules: Vec<Rule>,
        now: Timestamp,
    ) -> Result<bool> {
        let rules = rules
            .into_iter()
            .map(|rule| CompiledRule::new(rule.q, rule.tags))
            .collect::<Result<Vec<_>>>()?;
        let (reply, done) = oneshot::channel();
        self.send(Job::Tags(TagJob::SetRules {
            inbox: inbox.clone(),
            rules,
            now,
            reply,
        }))
        .await?;
        done.await.map_err(|_| StoreError::Closed)?
    }

    /// Records a release on its message. `false` when the message is gone.
    pub async fn record_release(&self, message: Id, release: Release) -> Result<bool> {
        let (reply, done) = oneshot::channel();
        self.send(Job::Tags(TagJob::Release {
            message,
            release,
            reply,
        }))
        .await?;
        done.await.map_err(|_| StoreError::Closed)?
    }
}

/// The releases of a message, oldest first.
pub(crate) async fn releases(pool: &sqlx::SqlitePool, message: Id) -> Result<Vec<Release>> {
    let rows = sqlx::query(
        "SELECT id, at, rcpt_to, from_header, subject_prefix, ok, reply FROM message_releases \
         WHERE message = (SELECT rowid FROM messages WHERE id = ?) ORDER BY at, id",
    )
    .bind(&message.as_ulid().to_bytes()[..])
    .fetch_all(pool)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(Release {
                id: crate::query::id(row.try_get("id")?)?,
                at: Timestamp::from_millis(row.try_get("at")?),
                to: serde_json::from_str(row.try_get("rcpt_to")?).map_err(StoreError::database)?,
                from: row.try_get("from_header")?,
                subject_prefix: row.try_get("subject_prefix")?,
                ok: row.try_get("ok")?,
                reply: row.try_get("reply")?,
            })
        })
        .collect()
}

/// The rules of every inbox by inbox id, as the writer loads them on start. A stored query
/// that no longer parses is skipped with a warning.
pub(crate) async fn load_rules(
    conn: &mut SqliteConnection,
) -> Result<HashMap<i64, Vec<CompiledRule>>> {
    let rows = sqlx::query("SELECT inbox_id, q, tags FROM inbox_rules ORDER BY inbox_id, position")
        .fetch_all(conn)
        .await?;
    let mut rules: HashMap<i64, Vec<CompiledRule>> = HashMap::new();
    for row in rows {
        let inbox_id: i64 = row.try_get("inbox_id")?;
        let q: String = row.try_get("q")?;
        let tags = serde_json::from_str(row.try_get("tags")?).map_err(StoreError::database)?;
        match CompiledRule::new(q, tags) {
            Ok(rule) => rules.entry(inbox_id).or_default().push(rule),
            Err(error) => tracing::warn!("a tag rule of inbox {inbox_id} is skipped: {error}"),
        }
    }
    Ok(rules)
}

/// Runs each inbox's rules over the messages just inserted, in order, and stores the tags
/// they add after the ones the message brought. A rule sees the tags of the rules before it.
pub(super) async fn apply_rules(
    conn: &mut SqliteConnection,
    inboxes: &HashMap<InboxName, Inbox>,
    rows: &mut [Row],
) -> Result<()> {
    let mut names: Option<HashMap<String, i64>> = None;
    for row in rows {
        let rules = &inboxes[&row.message.inbox].rules;
        if rules.is_empty() {
            continue;
        }
        let names = names.get_or_insert_with(|| {
            inboxes
                .iter()
                .map(|(name, inbox)| (name.as_str().to_owned(), inbox.id))
                .collect()
        });
        let context = Context {
            tz: &TimeZone::UTC,
            now: row.message.received_at,
            inboxes: names,
        };
        let rowid: i64 = sqlx::query_scalar("SELECT rowid FROM messages WHERE id = ?")
            .bind(&row.id.as_ulid().to_bytes()[..])
            .fetch_one(&mut *conn)
            .await?;
        for rule in rules {
            if row.tags.len() >= MAX_TAGS {
                break;
            }
            if !matches(conn, rowid, &rule.query, &context).await? {
                continue;
            }
            let merged = merge_tags([&row.tags[..], &rule.tags]);
            insert_tags(conn, rowid, row.tags.len(), &merged[row.tags.len()..]).await?;
            row.tags = merged;
        }
    }
    Ok(())
}

/// Whether the message with this rowid matches the query.
async fn matches(
    conn: &mut SqliteConnection,
    rowid: i64,
    query: &Query,
    context: &Context<'_>,
) -> Result<bool> {
    let filter = Filter::compile(query, None, context);
    // The rowid goes to the table that drives the query, so the index looks up one row.
    let one = format!("{}.rowid = {rowid}", filter.driver());
    let sql = format!("SELECT 1 {} LIMIT 1", filter.source(Some(&one), false));
    let found = filter
        .bind(sqlx::query(AssertSqlSafe(sql)))
        .fetch_optional(conn)
        .await?;
    Ok(found.is_some())
}

/// Stores `tags` for a message from `position` on.
async fn insert_tags(
    conn: &mut SqliteConnection,
    rowid: i64,
    position: usize,
    tags: &[String],
) -> Result<()> {
    if tags.is_empty() {
        return Ok(());
    }
    let rows: Vec<(i64, usize, &str)> = tags
        .iter()
        .enumerate()
        .map(|(at, tag)| (rowid, position + at, tag.as_str()))
        .collect();
    sqlx::query(
        "INSERT INTO message_tags (message, position, tag) \
         SELECT value ->> 0, value ->> 1, value ->> 2 FROM json_each(?)",
    )
    .bind(serde_json::to_string(&rows).map_err(StoreError::database)?)
    .execute(conn)
    .await?;
    Ok(())
}

impl Writer {
    pub(super) async fn tag_job(&mut self, job: TagJob) {
        match job {
            TagJob::SetTags {
                selection,
                add,
                remove,
                reply,
            } => {
                let _ = reply.send(self.set_tags(selection, add, remove).await);
            }
            TagJob::SetRules {
                inbox,
                rules,
                now,
                reply,
            } => {
                let _ = reply.send(self.set_rules(inbox, rules, now).await);
            }
            TagJob::Release {
                message,
                release,
                reply,
            } => {
                let _ = reply.send(self.record_release(message, release).await);
            }
        }
    }

    async fn set_tags(
        &mut self,
        selection: Selection,
        add: Vec<String>,
        remove: Vec<String>,
    ) -> Result<Vec<InboxChange>> {
        let mut tx = self.conn.begin_with("BEGIN IMMEDIATE").await?;
        let selected = select(&mut tx, &selection, None, u32::MAX).await?;
        let rowids: Vec<i64> = selected.iter().map(|message| message.rowid).collect();
        let rowids_json = serde_json::to_string(&rowids).map_err(StoreError::database)?;
        let rows: Vec<(i64, String)> = sqlx::query_as(
            "SELECT message, tag FROM message_tags \
             WHERE message IN (SELECT value FROM json_each(?)) ORDER BY message, position",
        )
        .bind(&rowids_json)
        .fetch_all(&mut *tx)
        .await?;
        let mut current: HashMap<i64, Vec<String>> = HashMap::new();
        for (rowid, tag) in rows {
            current.entry(rowid).or_default().push(tag);
        }

        let mut changed = Vec::new();
        for message in &selected {
            let before = current.remove(&message.rowid).unwrap_or_default();
            let mut after: Vec<String> = before
                .iter()
                .filter(|tag| !remove.contains(tag))
                .cloned()
                .collect();
            for tag in &add {
                if !after.contains(tag) {
                    after.push(tag.clone());
                }
            }
            if after.len() > MAX_TAGS {
                return Err(StoreError::TooManyTags);
            }
            if after != before {
                changed.push((message, after));
            }
        }

        let changed_rowids: Vec<i64> = changed.iter().map(|(message, _)| message.rowid).collect();
        sqlx::query("DELETE FROM message_tags WHERE message IN (SELECT value FROM json_each(?))")
            .bind(serde_json::to_string(&changed_rowids).map_err(StoreError::database)?)
            .execute(&mut *tx)
            .await?;
        for (message, tags) in &changed {
            insert_tags(&mut tx, message.rowid, 0, tags).await?;
        }
        tx.commit().await?;

        let mut changes: Vec<InboxChange> = Vec::new();
        for (name, inbox) in &self.inboxes {
            let ids: Vec<Id> = changed
                .iter()
                .filter(|(message, _)| message.inbox_id == inbox.id)
                .map(|(message, _)| message.id)
                .collect();
            if !ids.is_empty() {
                changes.push(InboxChange {
                    inbox: name.clone(),
                    ids,
                    total: inbox.total,
                    unread: inbox.unread,
                });
            }
        }
        Ok(changes)
    }

    async fn set_rules(
        &mut self,
        name: InboxName,
        rules: Vec<CompiledRule>,
        now: Timestamp,
    ) -> Result<bool> {
        let mut tx = self.conn.begin_with("BEGIN IMMEDIATE").await?;
        let (mut inbox, created) = match self.inboxes.get(&name) {
            Some(inbox) => (inbox.clone(), false),
            None => (create_inbox(&mut tx, &name, now).await?, true),
        };
        let stored: Vec<(i64, usize, &str, String)> = rules
            .iter()
            .enumerate()
            .map(|(position, rule)| {
                let tags = serde_json::to_string(&rule.tags).map_err(StoreError::database)?;
                Ok((inbox.id, position, rule.q.as_str(), tags))
            })
            .collect::<Result<_>>()?;
        sqlx::query(
            "DELETE FROM inbox_rules WHERE inbox_id = ?; \
             INSERT INTO inbox_rules (inbox_id, position, q, tags) \
             SELECT value ->> 0, value ->> 1, value ->> 2, value ->> 3 FROM json_each(?)",
        )
        .bind(inbox.id)
        .bind(serde_json::to_string(&stored).map_err(StoreError::database)?)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        inbox.rules = rules;
        self.inboxes.insert(name, inbox);
        Ok(created)
    }

    async fn record_release(&mut self, message: Id, release: Release) -> Result<bool> {
        let done = sqlx::query(
            "INSERT INTO message_releases (id, message, at, rcpt_to, from_header, \
             subject_prefix, ok, reply) SELECT ?, rowid, ?, ?, ?, ?, ?, ? FROM messages WHERE id = ?",
        )
        .bind(release.id.as_ulid().to_bytes().to_vec())
        .bind(release.at.as_millis())
        .bind(serde_json::to_string(&release.to).map_err(StoreError::database)?)
        .bind(release.from)
        .bind(release.subject_prefix)
        .bind(release.ok)
        .bind(release.reply)
        .bind(message.as_ulid().to_bytes().to_vec())
        .execute(&mut self.conn)
        .await?;
        Ok(done.rows_affected() == 1)
    }
}
