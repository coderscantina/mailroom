//! Reads: the search language compiled to SQL, and message lists.
//!
//! A list is newest first, which is `messages.rowid` descending. A query with text runs
//! from the FTS5 index: SQLite walks the matches from the highest rowid down and stops at
//! the page size, and the total is counted in the index alone when nothing else filters.
//! Flags, dates and sizes are checked in the narrow `messages` table.

use std::collections::HashMap;

use jiff::tz::TimeZone;
use mailroom_api::{
    Address, ChaosSettings, Id, Inbox, InboxName, InboxSettings, InboxSummary, MessageSummary,
    Page, Timestamp,
};
use mailroom_mail::search::{Expr, Has, Query, Term, TextField};
use serde::{Deserialize, Serialize};
use sqlx::sqlite::{SqliteArguments, SqliteConnection, SqlitePool, SqliteRow};
use sqlx::{AssertSqlSafe, Row as _};

use crate::{Result, StoreError};

/// The columns of a list row, in the order [`summary`] reads them: `m` is `messages` and
/// `t` is `message_text`.
pub(crate) const SUMMARY_COLUMNS: &str = "m.id, (SELECT name FROM inboxes WHERE id = m.inbox_id) AS inbox, \
    m.received_at, t.date, t.message_id, t.subject, t.addresses, t.snippet, m.size, \
    m.attachment_count, m.link_count, m.code_count, m.has_html, m.read, \
    (SELECT json_group_array(tag) FROM (SELECT tag FROM message_tags \
     WHERE message = m.rowid ORDER BY position)) AS tags";

/// Free words search every text column: all but the headers and the inbox token.
const TEXT_COLUMNS: &str = "-{inbox headers}";

/// A page cursor as a rowid bound: the newest message older than the cursor id.
const BEFORE: &str = "(SELECT rowid FROM messages WHERE id < ? ORDER BY id DESC LIMIT 1)";

/// The addresses of a message as the `addresses` column stores them.
#[derive(Serialize)]
pub(crate) struct AddressesRef<'a> {
    pub from: Option<&'a Address>,
    pub to: &'a [Address],
    pub cc: &'a [Address],
    pub bcc: &'a [Address],
    pub reply_to: &'a [Address],
}

#[derive(Deserialize)]
struct Addresses {
    from: Option<Address>,
    to: Vec<Address>,
    cc: Vec<Address>,
    bcc: Vec<Address>,
    reply_to: Vec<Address>,
}

/// The token the `inbox` column of the search index holds for an inbox.
pub(crate) fn inbox_token(inbox_id: i64) -> String {
    format!("i{inbox_id}")
}

/// A compiled query: an FTS5 query for the part of it that is text, and a condition over
/// `messages m` for the rest.
#[derive(Debug, Default)]
pub(crate) struct Filter {
    /// Runs as `search MATCH ?`. `None` when the query has no text at its top level.
    fts: Option<String>,
    /// Empty when nothing but `fts` filters.
    sql: String,
    binds: Vec<Bind>,
}

#[derive(Debug, Clone)]
enum Bind {
    Text(String),
    Int(i64),
}

/// What compiling needs to know besides the query.
pub(crate) struct Context<'a> {
    pub tz: &'a TimeZone,
    pub now: Timestamp,
    /// Every inbox by name. An unknown one gets id 0, which no message has.
    pub inboxes: &'a HashMap<String, i64>,
}

impl Context<'_> {
    fn inbox_id(&self, inbox: &InboxName) -> i64 {
        self.inboxes.get(inbox.as_str()).copied().unwrap_or(0)
    }

    /// The FTS5 query of a subtree made only of text terms and inboxes. `None` when it has
    /// another kind of term, a term without a token, or nothing positive to start from.
    fn fts(&self, expr: &Expr) -> Option<String> {
        match expr {
            Expr::And(items) => {
                // FTS5 only knows `a NOT b`, so a negation needs a positive term beside it.
                let (negative, positive): (Vec<&Expr>, Vec<&Expr>) =
                    items.iter().partition(|item| matches!(item, Expr::Not(_)));
                let positive: Option<Vec<String>> =
                    positive.into_iter().map(|item| self.fts(item)).collect();
                let positive = positive.filter(|terms| !terms.is_empty())?.join(" AND ");
                let negative: Option<Vec<String>> = negative
                    .into_iter()
                    .map(|item| match item {
                        Expr::Not(inner) => self.fts(inner),
                        _ => None,
                    })
                    .collect();
                let negative = negative?;
                if negative.is_empty() {
                    Some(format!("({positive})"))
                } else {
                    Some(format!("(({positive}) NOT ({}))", negative.join(" OR ")))
                }
            }
            Expr::Or(items) => {
                let terms: Option<Vec<String>> = items.iter().map(|item| self.fts(item)).collect();
                Some(format!("({})", terms?.join(" OR ")))
            }
            Expr::Not(_) => None,
            Expr::Term(Term::Text {
                field,
                text,
                prefix,
            }) => {
                let columns = match field {
                    TextField::Any => TEXT_COLUMNS,
                    TextField::From => "sender",
                    TextField::To => "{recipients cc bcc}",
                    TextField::Cc => "cc",
                    TextField::Bcc => "bcc",
                    TextField::Subject => "subject",
                };
                let star = if *prefix { " *" } else { "" };
                has_token(text).then(|| format!("{columns} : {}{star}", phrase(text)))
            }
            Expr::Term(Term::Header { name, value }) => {
                let text = match value {
                    Some(value) => format!("{name} {value}"),
                    None => name.clone(),
                };
                has_token(&text).then(|| format!("headers : {}", phrase(&text)))
            }
            Expr::Term(Term::Inbox(inbox)) => Some(format!(
                "inbox : {}",
                phrase(&inbox_token(self.inbox_id(inbox)))
            )),
            Expr::Term(_) => None,
        }
    }
}

impl Filter {
    /// Compiles a parsed query, limited to `inbox` when given.
    pub(crate) fn compile(query: &Query, inbox: Option<&InboxName>, context: &Context<'_>) -> Self {
        // The top level is a list of conditions that all have to hold.
        let scope = inbox.map(|inbox| Expr::Term(Term::Inbox(inbox.clone())));
        let mut items: Vec<&Expr> = match &query.root {
            Some(Expr::And(items)) => items.iter().collect(),
            Some(root) => vec![root],
            None => Vec::new(),
        };
        items.extend(&scope);

        // Text conditions share one index query: `(a AND b) NOT (c OR d)`. Inboxes join it
        // when there is text, and stay a plain comparison when there is none.
        let is_inbox = |item: &Expr| matches!(item, Expr::Term(Term::Inbox(_)));
        let has_text = items
            .iter()
            .any(|item| !is_inbox(item) && context.fts(item).is_some());
        let (mut positive, mut negative, mut rest) = (Vec::new(), Vec::new(), Vec::new());
        for item in items {
            let negated = match item {
                Expr::Not(inner) => context.fts(inner),
                _ => None,
            };
            match (has_text, negated, context.fts(item)) {
                (true, Some(fts), _) => negative.push(fts),
                (true, None, Some(fts)) => positive.push(fts),
                _ => rest.push(item),
            }
        }
        let mut filter = Self::default();
        if has_text {
            let positive = positive.join(" AND ");
            filter.fts = Some(if negative.is_empty() {
                positive
            } else {
                format!("({positive}) NOT ({})", negative.join(" OR "))
            });
        }
        for (index, item) in rest.into_iter().enumerate() {
            if index > 0 {
                filter.sql.push_str(" AND ");
            }
            filter.expr(item, context);
        }
        filter
    }

    fn expr(&mut self, expr: &Expr, context: &Context<'_>) {
        // A nested subtree of text terms runs as one index query.
        if let Some(fts) = context
            .fts(expr)
            .filter(|_| !matches!(expr, Expr::Term(Term::Inbox(_))))
        {
            return self.push(
                "m.rowid IN (SELECT rowid FROM search WHERE search MATCH ?)",
                Bind::Text(fts),
            );
        }
        match expr {
            Expr::And(items) => self.joined(items, " AND ", context),
            Expr::Or(items) => self.joined(items, " OR ", context),
            Expr::Not(inner) => {
                self.sql.push_str("NOT ");
                self.expr(inner, context);
            }
            Expr::Term(term) => self.term(term, context),
        }
    }

    fn joined(&mut self, items: &[Expr], separator: &str, context: &Context<'_>) {
        self.sql.push('(');
        for (index, item) in items.iter().enumerate() {
            if index > 0 {
                self.sql.push_str(separator);
            }
            self.expr(item, context);
        }
        self.sql.push(')');
    }

    fn push(&mut self, condition: &str, bind: Bind) {
        self.sql.push_str(condition);
        self.binds.push(bind);
    }

    fn term(&mut self, term: &Term, context: &Context<'_>) {
        let when = |when: &mailroom_mail::search::When| {
            Bind::Int(when.resolve(context.tz, context.now).as_millis())
        };
        match term {
            // Text without a single token, such as `&`, limits nothing.
            Term::Text { .. } | Term::Header { .. } => self.sql.push('1'),
            Term::Inbox(inbox) => self.push("m.inbox_id = ?", Bind::Int(context.inbox_id(inbox))),
            Term::Tag(tag) => self.push(
                "m.rowid IN (SELECT message FROM message_tags WHERE tag = ?)",
                Bind::Text(tag.clone()),
            ),
            Term::MessageId(id) => self.push(
                "m.rowid IN (SELECT message FROM message_text WHERE message_id = ?)",
                Bind::Text(id.clone()),
            ),
            Term::Read(read) => self.push("m.read = ?", Bind::Int(i64::from(*read))),
            Term::Has(has) => self.sql.push_str(match has {
                Has::Attachment => "m.attachment_count > 0",
                Has::Link => "m.link_count > 0",
                Has::Code => "m.code_count > 0",
                Has::Html => "m.has_html = 1",
            }),
            Term::After(at) => self.push("m.received_at >= ?", when(at)),
            Term::Before(at) => self.push("m.received_at < ?", when(at)),
            Term::Larger(bytes) => self.push("m.size > ?", Bind::Int(clamp(*bytes))),
            Term::Smaller(bytes) => self.push("m.size < ?", Bind::Int(clamp(*bytes))),
        }
    }

    /// The alias of the table the rows come ordered by: the index when there is text.
    pub(crate) fn driver(&self) -> &'static str {
        match self.fts {
            Some(_) => "s",
            None => "m",
        }
    }

    /// `FROM ... WHERE ...` for the messages this filter selects. `extra` is one more
    /// condition, and `text` joins `message_text`.
    pub(crate) fn source(&self, extra: Option<&str>, text: bool) -> String {
        let mut conditions: Vec<&str> = Vec::new();
        let mut sql = match &self.fts {
            // CROSS JOIN keeps the index query in the outer loop, whatever the planner thinks.
            Some(_) => {
                conditions.push("s.search MATCH ?");
                "FROM search s CROSS JOIN messages m ON m.rowid = s.rowid".to_owned()
            }
            None => "FROM messages m".to_owned(),
        };
        if text {
            sql.push_str(" CROSS JOIN message_text t ON t.message = m.rowid");
        }
        if !self.sql.is_empty() {
            conditions.push(&self.sql);
        }
        conditions.extend(extra);
        if !conditions.is_empty() {
            sql.push_str(" WHERE ");
            sql.push_str(&conditions.join(" AND "));
        }
        sql
    }

    pub(crate) fn bind<'q>(
        &'q self,
        mut query: sqlx::query::Query<'q, sqlx::Sqlite, SqliteArguments>,
    ) -> sqlx::query::Query<'q, sqlx::Sqlite, SqliteArguments> {
        if let Some(fts) = &self.fts {
            query = query.bind(fts.as_str());
        }
        for bind in &self.binds {
            query = match bind {
                Bind::Text(text) => query.bind(text.as_str()),
                Bind::Int(int) => query.bind(*int),
            };
        }
        query
    }
}

fn clamp(bytes: u64) -> i64 {
    i64::try_from(bytes).unwrap_or(i64::MAX)
}

/// Whether the tokenizer finds a token in `text`: it splits at everything but letters and
/// digits.
fn has_token(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

/// User text as an FTS5 string, so FTS5 syntax in it is always literal.
fn phrase(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "\"\""))
}

/// One page of the messages matching `query`, newest first, limited to `inbox` when given.
pub(crate) async fn page(
    pool: &SqlitePool,
    query: &Query,
    inbox: Option<&InboxName>,
    tz: &TimeZone,
    now: Timestamp,
    before: Option<Id>,
    limit: u32,
) -> Result<Page<MessageSummary>> {
    let inboxes: HashMap<String, i64> = sqlx::query_as("SELECT name, id FROM inboxes")
        .fetch_all(pool)
        .await?
        .into_iter()
        .collect();
    let context = Context {
        tz,
        now,
        inboxes: &inboxes,
    };
    let filter = Filter::compile(query, inbox, &context);

    let total = async {
        let source = filter.source(None, false);
        let sql = match (&filter.fts, filter.sql.is_empty(), inbox) {
            // Nothing filters, or only the inbox does: the inbox counters have the answer.
            (None, true, _) => "SELECT coalesce(sum(total), 0) FROM inboxes".to_owned(),
            (None, false, Some(_)) if query.root.is_none() => {
                "SELECT coalesce(sum(total), 0) FROM inboxes WHERE id = ?".to_owned()
            }
            // Only text filters: the index counts its matches without a look at the rows.
            (Some(_), true, _) => "SELECT count(*) FROM search WHERE search MATCH ?".to_owned(),
            _ => format!("SELECT count(*) {source}"),
        };
        let row = filter
            .bind(sqlx::query(AssertSqlSafe(sql)))
            .fetch_one(pool)
            .await?;
        row.try_get::<u32, _>(0)
    };

    let order = filter.driver();
    let cursor = before.map(|_| format!("{order}.rowid <= {BEFORE}"));
    let source = filter.source(cursor.as_deref(), true);
    let sql = format!("SELECT {SUMMARY_COLUMNS} {source} ORDER BY {order}.rowid DESC LIMIT ?");
    let before = before.map(|id| id.as_ulid().to_bytes());
    let mut rows = filter.bind(sqlx::query(AssertSqlSafe(sql)));
    if let Some(before) = &before {
        rows = rows.bind(&before[..]);
    }
    // One row more than asked tells whether another page follows.
    let rows = rows.bind(i64::from(limit) + 1).fetch_all(pool);

    // The two reads are independent, so they run on two connections at once.
    let (total, rows) = tokio::try_join!(total, rows)?;
    let mut items = rows.iter().map(summary).collect::<Result<Vec<_>>>()?;
    let has_more = items.len() > limit as usize;
    items.truncate(limit as usize);
    Ok(Page {
        next_cursor: has_more.then(|| items.last().map(|last| last.id)).flatten(),
        items,
        total,
    })
}

/// A message a bulk change selected.
pub(crate) struct Selected {
    pub rowid: i64,
    pub id: Id,
    pub inbox_id: i64,
    pub read: bool,
}

/// The messages matching `query`, oldest first, at most `limit`, limited to `inbox` when
/// given. `extra` is one more condition on `messages m`. Runs on the writer's connection, so
/// a bulk change sees what it changes.
pub(crate) async fn matching(
    conn: &mut SqliteConnection,
    query: &Query,
    inbox: Option<&InboxName>,
    tz: &TimeZone,
    now: Timestamp,
    extra: Option<&str>,
    limit: u32,
) -> Result<Vec<Selected>> {
    let inboxes: HashMap<String, i64> = sqlx::query_as("SELECT name, id FROM inboxes")
        .fetch_all(&mut *conn)
        .await?
        .into_iter()
        .collect();
    let context = Context {
        tz,
        now,
        inboxes: &inboxes,
    };
    let filter = Filter::compile(query, inbox, &context);
    let sql = format!(
        "SELECT m.rowid, m.id, m.inbox_id, m.read {} ORDER BY m.rowid LIMIT ?",
        filter.source(extra, false)
    );
    let rows = filter
        .bind(sqlx::query(AssertSqlSafe(sql)))
        .bind(limit)
        .fetch_all(conn)
        .await?;
    rows.iter().map(selected).collect()
}

/// The messages with these ids. Unknown ids are left out.
pub(crate) async fn with_ids(conn: &mut SqliteConnection, ids: &[Id]) -> Result<Vec<Selected>> {
    let blobs: Vec<String> = ids
        .iter()
        .map(|id| {
            id.as_ulid()
                .to_bytes()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect()
        })
        .collect();
    let rows = sqlx::query(
        "SELECT rowid, id, inbox_id, read FROM messages \
         WHERE id IN (SELECT unhex(value) FROM json_each(?)) ORDER BY rowid",
    )
    .bind(serde_json::to_string(&blobs).map_err(StoreError::database)?)
    .fetch_all(conn)
    .await?;
    rows.iter().map(selected).collect()
}

fn selected(row: &SqliteRow) -> Result<Selected> {
    Ok(Selected {
        rowid: row.try_get(0)?,
        id: id(row.try_get(1)?)?,
        inbox_id: row.try_get(2)?,
        read: row.try_get(3)?,
    })
}

pub(crate) async fn inboxes(pool: &SqlitePool) -> Result<Vec<InboxSummary>> {
    let rows = sqlx::query(AssertSqlSafe(format!(
        "SELECT {INBOX_COLUMNS} FROM inboxes ORDER BY name"
    )))
    .fetch_all(pool)
    .await?;
    rows.iter().map(|row| Ok(inbox(row)?.summary)).collect()
}

/// The columns [`inbox`] reads.
const INBOX_COLUMNS: &str = "name, total, unread, latest_at, created_at, max_messages, \
    max_age_hours, plus_address_tags, chaos";

/// One inbox with its settings, or `None` when it does not exist.
pub(crate) async fn inbox_by_name(
    conn: impl sqlx::SqliteExecutor<'_>,
    name: &InboxName,
) -> Result<Option<Inbox>> {
    let row = sqlx::query(AssertSqlSafe(format!(
        "SELECT {INBOX_COLUMNS} FROM inboxes WHERE name = ?"
    )))
    .bind(name.as_str())
    .fetch_optional(conn)
    .await?;
    row.as_ref().map(inbox).transpose()
}

fn inbox(row: &SqliteRow) -> Result<Inbox> {
    let chaos = chaos(row.try_get("chaos")?)?;
    Ok(Inbox {
        summary: InboxSummary {
            name: inbox_name(row.try_get("name")?)?,
            total: row.try_get("total")?,
            unread: row.try_get("unread")?,
            latest_at: row
                .try_get::<Option<i64>, _>("latest_at")?
                .map(Timestamp::from_millis),
            chaos: chaos.is_on(),
            created_at: Timestamp::from_millis(row.try_get("created_at")?),
        },
        settings: InboxSettings {
            max_messages: row.try_get("max_messages")?,
            max_age_hours: row.try_get("max_age_hours")?,
            plus_address_tags: row.try_get("plus_address_tags")?,
            chaos,
        },
    })
}

/// The `chaos` column of an inbox: JSON, or NULL for every trigger off.
pub(crate) fn chaos(column: Option<&str>) -> Result<ChaosSettings> {
    match column {
        Some(json) => serde_json::from_str(json).map_err(StoreError::database),
        None => Ok(ChaosSettings::default()),
    }
}

/// The raw bytes of a message, or `None` when it does not exist.
pub(crate) async fn raw(pool: &SqlitePool, id: Id) -> Result<Option<Vec<u8>>> {
    let row = sqlx::query(
        "SELECT r.zstd, m.size FROM messages m JOIN raw r ON r.message = m.rowid WHERE m.id = ?",
    )
    .bind(&id.as_ulid().to_bytes()[..])
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let size: u32 = row.try_get("size")?;
    Ok(Some(zstd::bulk::decompress(
        row.try_get("zstd")?,
        size as usize,
    )?))
}

pub(crate) fn summary(row: &SqliteRow) -> Result<MessageSummary> {
    let addresses: Addresses =
        serde_json::from_str(row.try_get("addresses")?).map_err(StoreError::database)?;
    let tags: Vec<String> =
        serde_json::from_str(row.try_get("tags")?).map_err(StoreError::database)?;
    Ok(MessageSummary {
        id: id(row.try_get("id")?)?,
        inbox: inbox_name(row.try_get("inbox")?)?,
        received_at: Timestamp::from_millis(row.try_get("received_at")?),
        date: row
            .try_get::<Option<i64>, _>("date")?
            .map(Timestamp::from_millis),
        message_id: row.try_get("message_id")?,
        from: addresses.from,
        to: addresses.to,
        cc: addresses.cc,
        bcc: addresses.bcc,
        reply_to: addresses.reply_to,
        subject: row.try_get("subject")?,
        snippet: row.try_get("snippet")?,
        size: row.try_get("size")?,
        attachment_count: row.try_get("attachment_count")?,
        link_count: row.try_get("link_count")?,
        code_count: row.try_get("code_count")?,
        has_html: row.try_get("has_html")?,
        read: row.try_get("read")?,
        tags,
    })
}

/// A message id from its 16 stored bytes.
pub(crate) fn id(bytes: &[u8]) -> Result<Id> {
    let bytes: [u8; 16] = bytes
        .try_into()
        .map_err(|_| StoreError::database("a message id is not 16 bytes"))?;
    Ok(Id::from_ulid(ulid::Ulid::from_bytes(bytes)))
}

pub(crate) fn inbox_name(name: &str) -> Result<InboxName> {
    InboxName::normalize(name).ok_or_else(|| StoreError::database("an inbox has no name"))
}
