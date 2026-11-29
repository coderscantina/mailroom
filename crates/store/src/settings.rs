//! Inbox settings: reading them, changing them on the writer, and the chaos triggers, which
//! SMTP sessions ask for on every command and so are kept in memory. A child module of
//! `writer`, which owns the connection and its copy of each inbox.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use mailroom_api::{ChaosSettings, Inbox, InboxName, InboxPatch, Timestamp};
use sqlx::{Connection as _, Row as _};
use tokio::sync::oneshot;

use super::{Job, Writer, create_inbox};
use crate::{Result, Store, StoreError, query};

/// The chaos triggers of every inbox that has one on. The writer changes it after a commit.
#[derive(Debug, Clone, Default)]
pub(crate) struct ChaosMap(Arc<RwLock<HashMap<InboxName, ChaosSettings>>>);

impl ChaosMap {
    fn get(&self, inbox: &InboxName) -> ChaosSettings {
        let map = self.0.read().unwrap_or_else(|e| e.into_inner());
        map.get(inbox).copied().unwrap_or_default()
    }

    /// Sets the triggers of an inbox. Triggers that are all off drop its entry.
    pub(super) fn set(&self, inbox: &InboxName, chaos: ChaosSettings) {
        let mut map = self.0.write().unwrap_or_else(|e| e.into_inner());
        if chaos.is_on() {
            map.insert(inbox.clone(), chaos);
        } else {
            map.remove(inbox);
        }
    }
}

/// An inbox after a patch, and whether the patch created it.
pub(crate) type Patched = (Inbox, bool);

impl Store {
    /// One inbox with its settings. `None` when there is no such inbox.
    pub async fn inbox(&self, inbox: &InboxName) -> Result<Option<Inbox>> {
        query::inbox_by_name(&self.inner.read, inbox).await
    }

    /// Replaces the settings the patch holds and keeps the rest, creating the inbox when it
    /// does not exist. Returns the inbox and whether it was created. Retention caps apply
    /// from the next commit and the next [`Store::retain`], chaos from the next SMTP command.
    pub async fn patch_inbox(
        &self,
        inbox: &InboxName,
        patch: InboxPatch,
        now: Timestamp,
    ) -> Result<(Inbox, bool)> {
        let (reply, done) = oneshot::channel();
        self.send(Job::PatchInbox {
            inbox: inbox.clone(),
            patch,
            now,
            reply,
        })
        .await?;
        done.await.map_err(|_| StoreError::Closed)?
    }

    /// The chaos triggers of an inbox, from memory. All off for an unknown inbox.
    pub fn chaos(&self, inbox: &InboxName) -> ChaosSettings {
        self.inner.chaos.get(inbox)
    }
}

impl Writer {
    pub(super) async fn load_chaos(&mut self) -> Result<()> {
        let rows = sqlx::query("SELECT name, chaos FROM inboxes WHERE chaos IS NOT NULL")
            .fetch_all(&mut self.conn)
            .await?;
        for row in rows {
            let name = query::inbox_name(row.try_get("name")?)?;
            self.chaos.set(&name, query::chaos(row.try_get("chaos")?)?);
        }
        Ok(())
    }

    pub(super) async fn patch_inbox(
        &mut self,
        name: InboxName,
        patch: InboxPatch,
        now: Timestamp,
    ) -> Result<Patched> {
        let mut tx = self.conn.begin_with("BEGIN IMMEDIATE").await?;
        let (mut inbox, created) = match self.inboxes.get(&name) {
            Some(inbox) => (inbox.clone(), false),
            None => (create_inbox(&mut tx, &name, now).await?, true),
        };
        inbox.max_messages = patch.max_messages.unwrap_or(inbox.max_messages);
        inbox.max_age_hours = patch.max_age_hours.unwrap_or(inbox.max_age_hours);
        inbox.plus_address_tags = patch.plus_address_tags.unwrap_or(inbox.plus_address_tags);
        sqlx::query(
            "UPDATE inboxes SET max_messages = ?, max_age_hours = ?, plus_address_tags = ? \
             WHERE id = ?",
        )
        .bind(inbox.max_messages)
        .bind(inbox.max_age_hours)
        .bind(inbox.plus_address_tags)
        .bind(inbox.id)
        .execute(&mut *tx)
        .await?;
        if let Some(chaos) = patch.chaos {
            let any = chaos
                .triggers()
                .iter()
                .any(|(_, trigger)| trigger.is_some());
            let json = match any {
                true => Some(serde_json::to_string(&chaos).map_err(StoreError::database)?),
                false => None,
            };
            sqlx::query("UPDATE inboxes SET chaos = ? WHERE id = ?")
                .bind(json)
                .bind(inbox.id)
                .execute(&mut *tx)
                .await?;
        }
        let stored = query::inbox_by_name(&mut *tx, &name)
            .await?
            .ok_or_else(|| StoreError::database("the patched inbox is gone"))?;
        tx.commit().await?;
        self.chaos.set(&name, stored.settings.chaos);
        self.inboxes.insert(name, inbox);
        Ok((stored, created))
    }
}
