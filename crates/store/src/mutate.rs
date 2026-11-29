//! Changes to stored mail besides ingest and retention: the read flag, deletes and deleting
//! an inbox. They run on the writer like every other write, so the inbox counters stay
//! exact. A child module of `writer`, which owns the connection and the counters.

use jiff::tz::TimeZone;
use mailroom_api::{Id, InboxName, Timestamp};
use mailroom_mail::search::Query;
use sqlx::Connection as _;
use tokio::sync::oneshot;

use super::{Job, Victim, Writer, purge, save_counts};
use crate::query::{self, Selected};
use crate::{Result, Search, Store, StoreError};

/// The messages a change applies to.
#[derive(Debug, Clone)]
pub enum Select {
    /// These messages. Unknown ids are skipped.
    Ids(Vec<Id>),
    /// Every message matching the search, in `inbox` when given. An empty query selects
    /// every message.
    Search {
        search: Search,
        inbox: Option<InboxName>,
    },
}

/// What a change did to one inbox, for the live events the caller publishes after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboxChange {
    pub inbox: InboxName,
    /// The messages that changed, oldest first.
    pub ids: Vec<Id>,
    /// The inbox's counts after the change.
    pub total: u32,
    pub unread: u32,
}

/// [`Select`] with its query parsed, as the writer runs it.
#[derive(Debug, Clone)]
pub(crate) enum Selection {
    Ids(Vec<Id>),
    Query {
        query: Query,
        inbox: Option<InboxName>,
        tz: TimeZone,
        now: Timestamp,
    },
}

impl TryFrom<Select> for Selection {
    type Error = StoreError;

    fn try_from(select: Select) -> Result<Self> {
        Ok(match select {
            Select::Ids(ids) => Self::Ids(ids),
            Select::Search { search, inbox } => Self::Query {
                query: mailroom_mail::search::parse(&search.q)?,
                inbox,
                tz: search.tz,
                now: search.now,
            },
        })
    }
}

#[derive(Debug)]
pub(crate) enum Mutation {
    SetRead {
        selection: Selection,
        read: bool,
    },
    /// One batch of a delete. `ceiling` is the newest rowid the delete may touch, so mail
    /// that arrives while it runs stays; `None` on the first batch.
    Delete {
        selection: Selection,
        ceiling: Option<i64>,
    },
    DeleteInbox(InboxName),
}

#[derive(Debug, Default)]
pub(crate) struct Mutated {
    pub changes: Vec<InboxChange>,
    /// A delete has more to do: send it again with `ceiling`.
    pub more: bool,
    pub ceiling: i64,
}

impl Store {
    /// Sets the read flag. Returns the messages whose flag changed, one entry per inbox.
    pub async fn set_read(&self, select: Select, read: bool) -> Result<Vec<InboxChange>> {
        let selection = Selection::try_from(select)?;
        let mutated = self.mutate(Mutation::SetRead { selection, read }).await?;
        Ok(mutated.changes)
    }

    /// Deletes messages, permanently. A search deletes in batches, so a large delete never
    /// blocks ingest for long, and leaves mail that arrives while it runs. Returns what went,
    /// one entry per inbox.
    pub async fn delete(&self, select: Select) -> Result<Vec<InboxChange>> {
        let selection = Selection::try_from(select)?;
        let mut ceiling = None;
        let mut changes: Vec<InboxChange> = Vec::new();
        loop {
            let selection = selection.clone();
            let step = self.mutate(Mutation::Delete { selection, ceiling }).await?;
            for change in step.changes {
                match changes.iter_mut().find(|known| known.inbox == change.inbox) {
                    Some(known) => {
                        known.ids.extend(change.ids);
                        known.total = change.total;
                        known.unread = change.unread;
                    }
                    None => changes.push(change),
                }
            }
            if !step.more {
                return Ok(changes);
            }
            ceiling = Some(step.ceiling);
        }
    }

    /// Deletes an inbox, its settings and its mail in one transaction. `None` when there
    /// is no such inbox. The next message to that name creates it again.
    pub async fn delete_inbox(&self, inbox: &InboxName) -> Result<Option<InboxChange>> {
        let mutated = self.mutate(Mutation::DeleteInbox(inbox.clone())).await?;
        Ok(mutated.changes.into_iter().next())
    }

    async fn mutate(&self, mutation: Mutation) -> Result<Mutated> {
        let (reply, done) = oneshot::channel();
        self.send(Job::Mutate { mutation, reply }).await?;
        done.await.map_err(|_| StoreError::Closed)?
    }
}

impl Writer {
    pub(super) async fn mutate(&mut self, mutation: Mutation) -> Result<Mutated> {
        let result = match mutation {
            Mutation::SetRead { selection, read } => self.set_read(selection, read).await,
            Mutation::Delete { selection, ceiling } => self.delete(selection, ceiling).await,
            Mutation::DeleteInbox(inbox) => self.delete_inbox(inbox).await,
        };
        if result.is_err() {
            // The transaction rolled back, so the counts in memory may be off.
            if let Err(reload) = self.load_inboxes().await {
                tracing::error!("reloading inboxes failed: {reload}");
            }
        }
        result
    }

    async fn set_read(&mut self, selection: Selection, read: bool) -> Result<Mutated> {
        let mut tx = self.conn.begin_with("BEGIN IMMEDIATE").await?;
        let flag = if read { "m.read = 0" } else { "m.read = 1" };
        let selected: Vec<Selected> = select(&mut tx, &selection, Some(flag), u32::MAX)
            .await?
            .into_iter()
            .filter(|message| message.read != read)
            .collect();
        let rowids: Vec<i64> = selected.iter().map(|message| message.rowid).collect();
        sqlx::query("UPDATE messages SET read = ? WHERE rowid IN (SELECT value FROM json_each(?))")
            .bind(read)
            .bind(serde_json::to_string(&rowids).map_err(StoreError::database)?)
            .execute(&mut *tx)
            .await?;
        let mut changes = Vec::new();
        for (name, inbox) in &mut self.inboxes {
            let ids: Vec<Id> = selected
                .iter()
                .filter(|message| message.inbox_id == inbox.id)
                .map(|message| message.id)
                .collect();
            if ids.is_empty() {
                continue;
            }
            let count = ids.len() as u32;
            inbox.unread = match read {
                true => inbox.unread.saturating_sub(count),
                false => (inbox.unread + count).min(inbox.total),
            };
            changes.push(InboxChange {
                inbox: name.clone(),
                ids,
                total: inbox.total,
                unread: inbox.unread,
            });
        }
        let touched = changes.iter().map(|change| &self.inboxes[&change.inbox]);
        save_counts(&mut tx, touched).await?;
        tx.commit().await?;
        Ok(Mutated {
            changes,
            ..Mutated::default()
        })
    }

    async fn delete(&mut self, selection: Selection, ceiling: Option<i64>) -> Result<Mutated> {
        let mut tx = self.conn.begin_with("BEGIN IMMEDIATE").await?;
        let ceiling = match ceiling {
            Some(ceiling) => ceiling,
            None => sqlx::query_scalar::<_, Option<i64>>("SELECT max(rowid) FROM messages")
                .fetch_one(&mut *tx)
                .await?
                .unwrap_or(0),
        };
        let batch = self.tuning.purge_batch;
        let bound = format!("m.rowid <= {ceiling}");
        let selected = select(&mut tx, &selection, Some(&bound), batch).await?;
        let more = matches!(selection, Selection::Query { .. }) && selected.len() as u32 >= batch;
        let mut changes = Vec::new();
        for (name, inbox) in &mut self.inboxes {
            let victims: Vec<Victim> = selected
                .iter()
                .filter(|message| message.inbox_id == inbox.id)
                .map(|message| Victim {
                    rowid: message.rowid,
                    id: message.id,
                    read: message.read,
                })
                .collect();
            if victims.is_empty() {
                continue;
            }
            let ids = purge(&mut tx, inbox, victims).await?;
            changes.push(InboxChange {
                inbox: name.clone(),
                ids,
                total: inbox.total,
                unread: inbox.unread,
            });
        }
        let touched = changes.iter().map(|change| &self.inboxes[&change.inbox]);
        save_counts(&mut tx, touched).await?;
        tx.commit().await?;
        Ok(Mutated {
            changes,
            more,
            ceiling,
        })
    }

    async fn delete_inbox(&mut self, name: InboxName) -> Result<Mutated> {
        let Some(mut inbox) = self.inboxes.get(&name).cloned() else {
            return Ok(Mutated::default());
        };
        let mut tx = self.conn.begin_with("BEGIN IMMEDIATE").await?;
        let rows = sqlx::query_as::<_, (i64, Vec<u8>, bool)>(
            "SELECT rowid, id, read FROM messages WHERE inbox_id = ? ORDER BY rowid",
        )
        .bind(inbox.id)
        .fetch_all(&mut *tx)
        .await?;
        let mut victims = Vec::with_capacity(rows.len());
        for (rowid, id, read) in rows {
            let id = query::id(&id)?;
            victims.push(Victim { rowid, id, read });
        }
        let ids = purge(&mut tx, &mut inbox, victims).await?;
        sqlx::query("DELETE FROM inbox_rules WHERE inbox_id = ?; DELETE FROM inboxes WHERE id = ?")
            .bind(inbox.id)
            .bind(inbox.id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        self.inboxes.remove(&name);
        self.chaos.set(&name, Default::default());
        Ok(Mutated {
            changes: vec![InboxChange {
                inbox: name,
                ids,
                total: 0,
                unread: 0,
            }],
            ..Mutated::default()
        })
    }
}

pub(super) async fn select(
    conn: &mut sqlx::SqliteConnection,
    selection: &Selection,
    extra: Option<&str>,
    limit: u32,
) -> Result<Vec<Selected>> {
    match selection {
        Selection::Ids(ids) => query::with_ids(conn, ids).await,
        Selection::Query {
            query,
            inbox,
            tz,
            now,
        } => query::matching(conn, query, inbox.as_ref(), tz, *now, extra, limit).await,
    }
}
