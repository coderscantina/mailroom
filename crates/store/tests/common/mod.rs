//! Helpers shared by the store's integration tests.
#![allow(dead_code)]

use std::path::Path;

use jiff::tz::TimeZone;
use mailroom_api::{InboxName, Timestamp};
use mailroom_store::{Committed, Envelope, IngestedMessage, Search, Store, StoreOptions};
use sqlx::{AssertSqlSafe, ConnectOptions as _, Connection as _};

pub const NOW: &str = "2026-11-29T12:00:00Z";

pub fn at(time: &str) -> Timestamp {
    time.parse().unwrap()
}

pub fn inbox(name: &str) -> InboxName {
    InboxName::normalize(name).unwrap()
}

pub async fn open(dir: &Path) -> Store {
    // The reserve is off so the tests do not depend on the machine's free disk.
    let options = StoreOptions {
        disk_reserve_bytes: 0,
        ..StoreOptions::default()
    };
    Store::open(dir, options).await.unwrap()
}

/// A message from header lines and a body, with CRLF line breaks.
pub fn eml(headers: &[&str], body: &str) -> Vec<u8> {
    format!("{}\r\n\r\n{body}\r\n", headers.join("\r\n")).into_bytes()
}

pub fn message(inbox_name: &str, received_at: &str, raw: Vec<u8>) -> IngestedMessage {
    IngestedMessage {
        inbox: inbox(inbox_name),
        received_at: at(received_at),
        envelope: Envelope::default(),
        smtp_username: None,
        client_addr: None,
        helo: None,
        raw,
    }
}

/// Commits a short text message with this subject.
pub async fn send(store: &Store, inbox_name: &str, received_at: &str, subject: &str) -> Committed {
    let raw = eml(&[&format!("Subject: {subject}")], "Hello");
    store
        .commit(message(inbox_name, received_at, raw))
        .await
        .unwrap()
}

pub fn search(q: &str, tz: &str) -> Search {
    Search {
        q: q.to_owned(),
        tz: TimeZone::get(tz).unwrap(),
        now: at(NOW),
    }
}

/// The subjects of every message matching `q`, newest first.
pub async fn subjects(store: &Store, inbox_name: Option<&str>, q: &str) -> Vec<String> {
    let inbox = inbox_name.map(inbox);
    let page = store
        .messages(inbox.as_ref(), &search(q, "UTC"), None, 500)
        .await
        .unwrap();
    assert_eq!(page.total as usize, page.items.len(), "total of {q:?}");
    page.items.into_iter().map(|item| item.subject).collect()
}

/// Runs a statement on the database behind the store's back, for state no API sets yet.
pub async fn execute(dir: &Path, statement: &str) {
    let mut conn = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(dir.join("mailroom.db"))
        .connect()
        .await
        .unwrap();
    sqlx::query(AssertSqlSafe(statement.to_owned()))
        .execute(&mut conn)
        .await
        .unwrap();
    conn.close().await.unwrap();
}

/// Reads one number from the database behind the store's back.
pub async fn scalar(dir: &Path, statement: &str) -> i64 {
    let mut conn = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(dir.join("mailroom.db"))
        .connect()
        .await
        .unwrap();
    let value = sqlx::query_scalar(AssertSqlSafe(statement.to_owned()))
        .fetch_one(&mut conn)
        .await
        .unwrap();
    conn.close().await.unwrap();
    value
}
