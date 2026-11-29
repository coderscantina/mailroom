//! Reads for extraction, wait and assert: a message's links and codes, and the messages of
//! one inbox that match a query inside a window of arrival.

use std::collections::HashMap;

use mailroom_api::extract::{Code, Extract, Link};
use mailroom_api::{Id, InboxName, MessageSummary, Timestamp};
use mailroom_mail::{Extracted, Mail, html_lines, text_lines};
use sqlx::{AssertSqlSafe, Row as _};

use crate::query::{Context, Filter, SUMMARY_COLUMNS, summary};
use crate::{Result, Search, Store, StoreError};

/// Which messages a wait or assert counts, by arrival.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Since {
    /// Every stored message.
    All,
    /// Messages after this one.
    After(Id),
    /// Messages received at or after this moment.
    From(Timestamp),
}

/// The messages of an inbox a wait or assert looks at, besides its query.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub since: Since,
    /// Only messages from the first id through the second, both included. A waiter sets it
    /// to the messages a burst of live events announced.
    pub between: Option<(Id, Id)>,
    /// Only messages with a primary code or a primary link.
    pub extract: Extract,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    Oldest,
    Newest,
}

/// A matching message with what a wait answers besides its summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    pub summary: MessageSummary,
    pub primary_code: Option<String>,
    pub primary_link: Option<String>,
}

/// The primary code and link of the message in a list row.
const PRIMARY_COLUMNS: &str = "\
    (SELECT primary_code FROM message_extract WHERE message = m.rowid) AS primary_code, \
    (SELECT primary_link FROM message_extract WHERE message = m.rowid) AS primary_link";

impl Store {
    /// The links and codes of a message, `None` for an unknown id.
    pub async fn extraction(&self, id: Id) -> Result<Option<Extracted>> {
        let row = sqlx::query(
            "SELECT e.links, e.codes FROM messages m \
             LEFT JOIN message_extract e ON e.message = m.rowid WHERE m.id = ?",
        )
        .bind(&id.as_ulid().to_bytes()[..])
        .fetch_optional(&self.inner.read)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let links: Option<&str> = row.try_get("links")?;
        let codes: Option<&str> = row.try_get("codes")?;
        let links: Vec<Link> = links.map(from_json).transpose()?.unwrap_or_default();
        let codes: Vec<Code> = codes.map(from_json).transpose()?.unwrap_or_default();
        Ok(Some(Extracted { links, codes }))
    }

    /// The text body and the HTML body as text lines, for `body_contains`. `None` for an
    /// unknown id. Parses the stored message, so it is for one message at a time.
    pub async fn body_text(&self, id: Id) -> Result<Option<(String, String)>> {
        let Some(raw) = self.raw(id).await? else {
            return Ok(None);
        };
        let mail = Mail::parse(&raw);
        let text = mail
            .text()
            .map(|text| text_lines(&text))
            .unwrap_or_default();
        let html = mail
            .html()
            .map(|html| html_lines(&html))
            .unwrap_or_default();
        Ok(Some((text, html)))
    }

    /// Up to `limit` messages of `inbox` that match `search` inside `window`, oldest or
    /// newest first.
    pub async fn matches(
        &self,
        inbox: &InboxName,
        search: &Search,
        window: &Window,
        order: Order,
        limit: u32,
    ) -> Result<Vec<Match>> {
        let (filter, extra, binds) = self.window_filter(inbox, search, window).await?;
        let driver = filter.driver();
        let direction = match order {
            Order::Oldest => "ASC",
            Order::Newest => "DESC",
        };
        let source = filter.source(extra.as_deref(), true);
        let sql = format!(
            "SELECT {SUMMARY_COLUMNS}, {PRIMARY_COLUMNS} {source} \
             ORDER BY {driver}.rowid {direction} LIMIT ?"
        );
        let mut query = filter.bind(sqlx::query(AssertSqlSafe(sql)));
        for bind in &binds {
            query = bind.apply(query);
        }
        let rows = query
            .bind(i64::from(limit))
            .fetch_all(&self.inner.read)
            .await?;
        rows.iter()
            .map(|row| {
                Ok(Match {
                    summary: summary(row)?,
                    primary_code: row.try_get("primary_code")?,
                    primary_link: row.try_get("primary_link")?,
                })
            })
            .collect()
    }

    /// How many messages of `inbox` match `search` inside `window`.
    pub async fn count_matches(
        &self,
        inbox: &InboxName,
        search: &Search,
        window: &Window,
    ) -> Result<u32> {
        let (filter, extra, binds) = self.window_filter(inbox, search, window).await?;
        let sql = format!("SELECT count(*) {}", filter.source(extra.as_deref(), false));
        let mut query = filter.bind(sqlx::query(AssertSqlSafe(sql)));
        for bind in &binds {
            query = bind.apply(query);
        }
        let row = query.fetch_one(&self.inner.read).await?;
        Ok(row.try_get(0)?)
    }

    /// The compiled query for `inbox`, plus the window as one more condition and its binds.
    async fn window_filter(
        &self,
        inbox: &InboxName,
        search: &Search,
        window: &Window,
    ) -> Result<(Filter, Option<String>, Vec<WindowBind>)> {
        let query = mailroom_mail::search::parse(&search.q)?;
        let inboxes: HashMap<String, i64> = sqlx::query_as("SELECT name, id FROM inboxes")
            .fetch_all(&self.inner.read)
            .await?
            .into_iter()
            .collect();
        let context = Context {
            tz: &search.tz,
            now: search.now,
            inboxes: &inboxes,
        };
        let filter = Filter::compile(&query, Some(inbox), &context);
        // Rowid bounds go on the table the rows come from, so the index query stops early.
        let driver = filter.driver();
        let mut conditions = Vec::new();
        let mut binds = Vec::new();
        match window.since {
            Since::All => {}
            Since::After(id) => {
                conditions.push(format!(
                    "{driver}.rowid > coalesce((SELECT rowid FROM messages WHERE id <= ? \
                     ORDER BY id DESC LIMIT 1), 0)"
                ));
                binds.push(WindowBind::Id(id));
            }
            Since::From(at) => {
                conditions.push("m.received_at >= ?".to_owned());
                binds.push(WindowBind::Int(at.as_millis()));
            }
        }
        if let Some((first, last)) = window.between {
            conditions.push(format!(
                "{driver}.rowid >= coalesce((SELECT rowid FROM messages WHERE id >= ? \
                 ORDER BY id LIMIT 1), 9223372036854775807) \
                 AND {driver}.rowid <= coalesce((SELECT rowid FROM messages WHERE id <= ? \
                 ORDER BY id DESC LIMIT 1), 0)"
            ));
            binds.extend([WindowBind::Id(first), WindowBind::Id(last)]);
        }
        match window.extract {
            Extract::None => {}
            Extract::Code => conditions.push("m.code_count > 0".to_owned()),
            Extract::Link => conditions.push(
                "EXISTS (SELECT 1 FROM message_extract e WHERE e.message = m.rowid \
                 AND e.primary_link IS NOT NULL)"
                    .to_owned(),
            ),
        }
        let extra = (!conditions.is_empty()).then(|| conditions.join(" AND "));
        Ok((filter, extra, binds))
    }
}

enum WindowBind {
    Id(Id),
    Int(i64),
}

impl WindowBind {
    fn apply<'q>(
        &self,
        query: sqlx::query::Query<'q, sqlx::Sqlite, sqlx::sqlite::SqliteArguments>,
    ) -> sqlx::query::Query<'q, sqlx::Sqlite, sqlx::sqlite::SqliteArguments> {
        match self {
            Self::Id(id) => query.bind(id.as_ulid().to_bytes().to_vec()),
            Self::Int(int) => query.bind(*int),
        }
    }
}

pub(crate) fn from_json<T: serde::de::DeserializeOwned>(json: &str) -> Result<T> {
    serde_json::from_str(json).map_err(StoreError::database)
}
