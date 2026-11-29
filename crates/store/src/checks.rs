//! The cached HTML and link checks of a message (milestone 09). The HTML check is computed
//! on the first request and kept until the caniemail data or the check's rules change. The
//! link check is stored as the user last ran it. A child module of `writer`, which saves
//! both.

use mailroom_api::check::{HtmlCheck, LinkCheck, LinkCheckList};
use mailroom_api::{Id, Timestamp};
use mailroom_mail::Mail;
use mailroom_mail::check::{html_check, html_check_version};
use sqlx::Row as _;
use tokio::sync::oneshot;

use super::{Job, Writer};
use crate::extract::from_json;
use crate::{Result, Store, StoreError};

/// A check result for the writer to store.
#[derive(Debug)]
pub(crate) enum SaveCheck {
    Html {
        id: Id,
        version: String,
        json: String,
    },
    Links {
        id: Id,
        at: i64,
        json: String,
    },
}

impl Store {
    /// The HTML check of a message, from the cache or computed now. `None` for an unknown
    /// id and for a message without an HTML body.
    pub async fn html_check(&self, id: Id) -> Result<Option<HtmlCheck>> {
        let row = sqlx::query(
            "SELECT c.html_version, c.html FROM messages m \
             LEFT JOIN message_checks c ON c.message = m.rowid WHERE m.id = ?",
        )
        .bind(&id.as_ulid().to_bytes()[..])
        .fetch_optional(&self.inner.read)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let version = html_check_version();
        let cached: Option<&str> = row.try_get("html_version")?;
        if cached == Some(version.as_str()) {
            let json: Option<&str> = row.try_get("html")?;
            if let Some(json) = json {
                return from_json(json).map(Some);
            }
        }
        let Some(raw) = self.raw(id).await? else {
            return Ok(None);
        };
        let check = tokio::task::spawn_blocking(move || {
            Mail::parse(&raw).html().map(|html| html_check(&html))
        })
        .await
        .map_err(StoreError::database)?;
        let Some(check) = check else {
            return Ok(None);
        };
        let json = serde_json::to_string(&check).map_err(StoreError::database)?;
        self.save_check(SaveCheck::Html { id, version, json })
            .await?;
        Ok(Some(check))
    }

    /// The last link check of a message, empty with no `checked_at` when it never ran.
    /// `None` for an unknown id.
    pub async fn link_check(&self, id: Id) -> Result<Option<LinkCheckList>> {
        let row = sqlx::query(
            "SELECT c.links_at, c.links FROM messages m \
             LEFT JOIN message_checks c ON c.message = m.rowid WHERE m.id = ?",
        )
        .bind(&id.as_ulid().to_bytes()[..])
        .fetch_optional(&self.inner.read)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let at: Option<i64> = row.try_get("links_at")?;
        let json: Option<&str> = row.try_get("links")?;
        let items: Vec<LinkCheck> = json.map(from_json).transpose()?.unwrap_or_default();
        Ok(Some(LinkCheckList {
            items,
            checked_at: at.map(Timestamp::from_millis),
        }))
    }

    /// Stores a link check that finished at `at`, replacing the last one. A message deleted
    /// in the meantime stays deleted.
    pub async fn save_link_check(&self, id: Id, items: &[LinkCheck], at: Timestamp) -> Result<()> {
        let json = serde_json::to_string(items).map_err(StoreError::database)?;
        self.save_check(SaveCheck::Links {
            id,
            at: at.as_millis(),
            json,
        })
        .await
    }

    async fn save_check(&self, save: SaveCheck) -> Result<()> {
        let (reply, done) = oneshot::channel();
        self.send(Job::SaveCheck { save, reply }).await?;
        done.await.map_err(|_| StoreError::Closed)?
    }
}

impl Writer {
    pub(super) async fn save_check(&mut self, save: SaveCheck) -> Result<()> {
        let (query, id) = match &save {
            SaveCheck::Html { id, version, json } => (
                sqlx::query(
                    "INSERT INTO message_checks (message, html_version, html) \
                     SELECT rowid, ?, ? FROM messages WHERE id = ? \
                     ON CONFLICT (message) DO UPDATE SET html_version = excluded.html_version, \
                     html = excluded.html",
                )
                .bind(version.as_str())
                .bind(json.as_str()),
                id,
            ),
            SaveCheck::Links { id, at, json } => (
                sqlx::query(
                    "INSERT INTO message_checks (message, links_at, links) \
                     SELECT rowid, ?, ? FROM messages WHERE id = ? \
                     ON CONFLICT (message) DO UPDATE SET links_at = excluded.links_at, \
                     links = excluded.links",
                )
                .bind(*at)
                .bind(json.as_str()),
                id,
            ),
        };
        query
            .bind(id.as_ulid().to_bytes().to_vec())
            .execute(&mut self.conn)
            .await?;
        Ok(())
    }
}
