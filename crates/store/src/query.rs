//! Reads: the search language compiled to SQL, and message lists.

use jiff::tz::TimeZone;
use mailroom_api::{Address, Id, InboxName, InboxSummary, MessageSummary, Page, Timestamp};
use mailroom_mail::search::{Expr, Has, Query, Term, TextField};
use serde::{Deserialize, Serialize};
use sqlx::sqlite::{SqliteArguments, SqlitePool, SqliteRow};
use sqlx::{AssertSqlSafe, Row as _};

use crate::{Result, StoreError};

/// The columns of a message row, in the order [`summary`] reads them. `m` is `messages`.
const SUMMARY_COLUMNS: &str = "m.id, (SELECT name FROM inboxes WHERE id = m.inbox_id) AS inbox, \
    m.received_at, m.date, m.message_id, m.subject, m.addresses, m.snippet, m.size, \
    m.attachment_count, m.link_count, m.code_count, m.has_html, m.read, \
    (SELECT json_group_array(tag) FROM (SELECT tag FROM message_tags \
     WHERE message = m.rowid ORDER BY position)) AS tags";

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

/// A `WHERE` condition over `messages m` with its bound values.
#[derive(Debug, Default)]
pub(crate) struct Filter {
    sql: String,
    binds: Vec<Bind>,
}

#[derive(Debug, Clone)]
enum Bind {
    Text(String),
    Int(i64),
    Blob(Vec<u8>),
}

impl Filter {
    /// Compiles a parsed query. `tz` and `now` settle its dates.
    pub fn compile(query: &Query, tz: &TimeZone, now: Timestamp) -> Self {
        let mut filter = Self::default();
        match &query.root {
            Some(root) => filter.expr(root, tz, now),
            None => filter.sql.push('1'),
        }
        filter
    }

    fn is_match_all(&self) -> bool {
        self.sql == "1"
    }

    fn and(&mut self, condition: &str, bind: Bind) {
        self.sql.push_str(" AND ");
        self.sql.push_str(condition);
        self.binds.push(bind);
    }

    fn expr(&mut self, expr: &Expr, tz: &TimeZone, now: Timestamp) {
        // A subtree of text terms runs as one full-text query.
        if let Some(fts) = fts(expr) {
            return self.push(
                "m.rowid IN (SELECT rowid FROM search WHERE search MATCH ?)",
                Bind::Text(fts),
            );
        }
        match expr {
            Expr::And(items) => {
                // The text terms of an AND group share one MATCH. The rest stays SQL.
                let (text, rest): (Vec<&Expr>, Vec<&Expr>) =
                    items.iter().partition(|item| fts(item).is_some());
                self.sql.push('(');
                if !text.is_empty() {
                    let joined: Vec<String> = text.into_iter().filter_map(fts).collect();
                    self.push(
                        "m.rowid IN (SELECT rowid FROM search WHERE search MATCH ?)",
                        Bind::Text(joined.join(" AND ")),
                    );
                    self.sql.push_str(" AND ");
                }
                self.joined(&rest, " AND ", tz, now);
                self.sql.push(')');
            }
            Expr::Or(items) => {
                self.sql.push('(');
                self.joined(&items.iter().collect::<Vec<_>>(), " OR ", tz, now);
                self.sql.push(')');
            }
            Expr::Not(inner) => {
                self.sql.push_str("NOT ");
                self.expr(inner, tz, now);
            }
            Expr::Term(term) => self.term(term, tz, now),
        }
    }

    fn joined(&mut self, items: &[&Expr], separator: &str, tz: &TimeZone, now: Timestamp) {
        for (index, item) in items.iter().enumerate() {
            if index > 0 {
                self.sql.push_str(separator);
            }
            self.expr(item, tz, now);
        }
    }

    fn push(&mut self, condition: &str, bind: Bind) {
        self.sql.push_str(condition);
        self.binds.push(bind);
    }

    fn term(&mut self, term: &Term, tz: &TimeZone, now: Timestamp) {
        match term {
            // Text without a single token, such as `&`, limits nothing.
            Term::Text { .. } | Term::Header { .. } => self.sql.push('1'),
            Term::Inbox(inbox) => self.push(
                "m.inbox_id IS (SELECT id FROM inboxes WHERE name = ?)",
                Bind::Text(inbox.as_str().to_owned()),
            ),
            Term::Tag(tag) => self.push(
                "EXISTS (SELECT 1 FROM message_tags WHERE tag = ? AND message = m.rowid)",
                Bind::Text(tag.clone()),
            ),
            Term::MessageId(id) => self.push("m.message_id IS ?", Bind::Text(id.clone())),
            Term::Read(read) => self.push("m.read = ?", Bind::Int(i64::from(*read))),
            Term::Has(has) => self.sql.push_str(match has {
                Has::Attachment => "m.attachment_count > 0",
                Has::Link => "m.link_count > 0",
                Has::Code => "m.code_count > 0",
                Has::Html => "m.has_html = 1",
            }),
            Term::After(when) => self.push(
                "m.received_at >= ?",
                Bind::Int(when.resolve(tz, now).as_millis()),
            ),
            Term::Before(when) => self.push(
                "m.received_at < ?",
                Bind::Int(when.resolve(tz, now).as_millis()),
            ),
            Term::Larger(bytes) => self.push("m.size > ?", Bind::Int(clamp(*bytes))),
            Term::Smaller(bytes) => self.push("m.size < ?", Bind::Int(clamp(*bytes))),
        }
    }

    fn bind<'q>(
        &'q self,
        mut query: sqlx::query::Query<'q, sqlx::Sqlite, SqliteArguments>,
    ) -> sqlx::query::Query<'q, sqlx::Sqlite, SqliteArguments> {
        for bind in &self.binds {
            query = match bind {
                Bind::Text(text) => query.bind(text.as_str()),
                Bind::Int(int) => query.bind(*int),
                Bind::Blob(bytes) => query.bind(bytes.as_slice()),
            };
        }
        query
    }
}

fn clamp(bytes: u64) -> i64 {
    i64::try_from(bytes).unwrap_or(i64::MAX)
}

/// The FTS5 query of a subtree made only of text terms joined by AND and OR. `None` when
/// the subtree has another kind of term, a negation, or a term without a token.
fn fts(expr: &Expr) -> Option<String> {
    let group = |items: &[Expr], operator: &str| {
        let parts: Option<Vec<String>> = items.iter().map(fts).collect();
        Some(format!("({})", parts?.join(operator)))
    };
    match expr {
        Expr::And(items) => group(items, " AND "),
        Expr::Or(items) => group(items, " OR "),
        Expr::Not(_) => None,
        Expr::Term(Term::Text {
            field,
            text,
            prefix,
        }) => {
            let columns = match field {
                TextField::Any => "{subject sender recipients cc bcc body html_text}",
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
        Expr::Term(_) => None,
    }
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

/// One page of messages matching `filter`, newest first.
pub(crate) async fn page(
    pool: &SqlitePool,
    mut filter: Filter,
    inbox: Option<&InboxName>,
    before: Option<Id>,
    limit: u32,
) -> Result<Page<MessageSummary>> {
    let count_all = filter.is_match_all();
    if let Some(inbox) = inbox {
        filter.and(
            "m.inbox_id IS (SELECT id FROM inboxes WHERE name = ?)",
            Bind::Text(inbox.as_str().to_owned()),
        );
    }
    let total = async {
        if count_all {
            // Without a query the inbox counters have the answer.
            let sql = match inbox {
                Some(_) => "SELECT coalesce(sum(total), 0) FROM inboxes WHERE name = ?",
                None => "SELECT coalesce(sum(total), 0) FROM inboxes",
            };
            let query = sqlx::query_scalar::<_, u32>(sql);
            let query = match inbox {
                Some(inbox) => query.bind(inbox.as_str()),
                None => query,
            };
            return query.fetch_one(pool).await;
        }
        let sql = format!("SELECT count(*) FROM messages m WHERE {}", filter.sql);
        let row = filter
            .bind(sqlx::query(AssertSqlSafe(sql)))
            .fetch_one(pool)
            .await?;
        row.try_get::<u32, _>(0)
    };

    let mut paged = Filter {
        sql: filter.sql.clone(),
        binds: filter.binds.clone(),
    };
    if let Some(before) = before {
        paged.and("m.id < ?", Bind::Blob(before.as_ulid().to_bytes().to_vec()));
    }
    let sql = format!(
        "SELECT {SUMMARY_COLUMNS} FROM messages m WHERE {} ORDER BY m.id DESC LIMIT ?",
        paged.sql
    );
    // One row more than asked tells whether another page follows.
    let rows = paged
        .bind(sqlx::query(AssertSqlSafe(sql)))
        .bind(i64::from(limit) + 1)
        .fetch_all(pool);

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

pub(crate) async fn inboxes(pool: &SqlitePool) -> Result<Vec<InboxSummary>> {
    let rows =
        sqlx::query("SELECT name, total, unread, latest_at, created_at FROM inboxes ORDER BY name")
            .fetch_all(pool)
            .await?;
    rows.iter()
        .map(|row| {
            Ok(InboxSummary {
                name: inbox_name(row.try_get("name")?)?,
                total: row.try_get("total")?,
                unread: row.try_get("unread")?,
                latest_at: row
                    .try_get::<Option<i64>, _>("latest_at")?
                    .map(Timestamp::from_millis),
                // Chaos settings come with milestone 07.
                chaos: false,
                created_at: Timestamp::from_millis(row.try_get("created_at")?),
            })
        })
        .collect()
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

fn summary(row: &SqliteRow) -> Result<MessageSummary> {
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

fn inbox_name(name: &str) -> Result<InboxName> {
    InboxName::normalize(name).ok_or_else(|| StoreError::database("an inbox has no name"))
}
