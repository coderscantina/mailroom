//! The search test table of the API contract (docs/contracts/api.md), run against a store.

mod common;

use common::{eml, execute, inbox, message, open, search, subjects};
use mailroom_store::{Envelope, Store, StoreError};

/// Four messages, named by their subjects: Reset, Order, News and Verify.
async fn corpus(dir: &std::path::Path) -> Store {
    let store = open(dir).await;
    let reset = eml(
        &[
            "From: Alice Shop <alice@shop.test>",
            "To: bob@example.test",
            "Subject: Reset",
            "Message-ID: <abc@shop.test>",
            "X-Mailer: Laravel",
            "X-Tags: checkout",
        ],
        "Hi Bob, reset your password here: https://shop.test/r?t=1. Passwords expire. Code 482913.",
    );
    let order = eml(
        &[
            "From: orders@shop.test",
            "To: carol@example.test",
            "Subject: Order confirmed",
            "MIME-Version: 1.0",
            "Content-Type: multipart/mixed; boundary=\"b\"",
        ],
        "--b\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Your <b>e-mail</b> receipt</p>\r\n\
         --b\r\nContent-Type: application/pdf\r\nContent-Disposition: attachment; filename=\"r.pdf\"\r\n\
         Content-Transfer-Encoding: base64\r\n\r\nJVBERi0xLjQK\r\n--b--",
    );
    let news = eml(
        &[
            "From: B News <b@letters.test>",
            "To: dave@example.test",
            "Subject: News",
            "List-Unsubscribe: <https://letters.test/u/1>",
            "X-Tags: spam",
        ],
        "Pick a or b in this newsletter. They say \"hi\" now.",
    );
    let verify = eml(
        &[
            "From: A Bot <a@other.test>",
            "To: erin@example.test",
            "Cc: Bob Cc <bob@cc.test>",
            "Subject: Verify",
        ],
        &format!(
            "Please verify. Your code is 739104. {}",
            "padding ".repeat(80_000)
        ),
    );

    let mut news = message("default", "2026-11-28T23:30:00Z", news);
    news.envelope = Envelope {
        mail_from: "b@letters.test".to_owned(),
        // The second recipient is in no header, so it counts as Bcc.
        rcpt_to: vec!["dave@example.test".to_owned(), "audit@shop.test".to_owned()],
    };
    for message in [
        message("default", "2026-11-27T10:00:00Z", verify),
        news,
        message("shop", "2026-11-29T09:00:00Z", order),
        message("shop", "2026-11-29T11:55:00Z", reset),
    ] {
        store.commit(message).await.unwrap();
    }
    // The read flag has no setter before milestone 04, so it is set directly.
    let update = async |set: &str, subject: &str| {
        let statement = format!(
            "UPDATE messages SET {set} WHERE rowid = \
             (SELECT message FROM message_text WHERE subject = '{subject}')"
        );
        execute(dir, &statement).await;
    };
    update("read = 1", "Verify").await;
    store
}

async fn found(store: &Store, q: &str, tz: &str) -> Vec<String> {
    let page = store
        .messages(None, &search(q, tz), None, 50)
        .await
        .unwrap();
    assert_eq!(page.total as usize, page.items.len(), "total of {q:?}");
    let mut subjects: Vec<String> = page.items.into_iter().map(|item| item.subject).collect();
    subjects.sort();
    subjects
}

#[tokio::test]
async fn the_valid_rows_of_the_test_table_find_their_messages() {
    let dir = tempfile::tempdir().unwrap();
    let store = corpus(dir.path()).await;
    let all = ["News", "Order confirmed", "Reset", "Verify"];
    let rows: [(u32, &str, &str, &[&str]); 33] = [
        (1, "reset", "UTC", &["Reset"]),
        (2, "Reset PASSWORD", "UTC", &["Reset"]),
        (3, "\"reset your password\"", "UTC", &["Reset"]),
        (4, "pass*", "UTC", &["Reset"]),
        (5, "e-mail", "UTC", &["Order confirmed"]),
        (6, "a or b", "UTC", &["News"]),
        (7, "from:alice@shop.test", "UTC", &["Reset"]),
        (8, "from:shop.test", "UTC", &["Order confirmed", "Reset"]),
        (9, "FROM:Alice", "UTC", &["Reset"]),
        (10, "to:bob", "UTC", &["Reset", "Verify"]),
        (11, "bcc:audit@shop.test", "UTC", &["News"]),
        (
            12,
            "subject:\"order confirmed\"",
            "UTC",
            &["Order confirmed"],
        ),
        (13, "inbox:Shop", "UTC", &["Order confirmed", "Reset"]),
        (14, "tag:checkout", "UTC", &["Reset"]),
        (15, "message-id:<abc@shop.test>", "UTC", &["Reset"]),
        (15, "message-id:abc@shop.test", "UTC", &["Reset"]),
        (16, "header:X-Mailer=Laravel", "UTC", &["Reset"]),
        (17, "header:List-Unsubscribe", "UTC", &["News"]),
        (18, "is:unread has:attachment", "UTC", &["Order confirmed"]),
        (19, "has:code -has:link", "UTC", &["Verify"]),
        (20, "after:10m", "UTC", &["Reset"]),
        (21, "before:2026-11-29", "Europe/Vienna", &["Verify"]),
        (22, "after:2026-11-28 before:2026-11-29", "UTC", &["News"]),
        (23, "after:14:30", "Europe/Vienna", &[]),
        (
            24,
            "after:2026-11-29T08:00Z",
            "Europe/Vienna",
            &["Order confirmed", "Reset"],
        ),
        (
            25,
            "after:yesterday",
            "UTC",
            &["News", "Order confirmed", "Reset"],
        ),
        (26, "larger:500k", "UTC", &["Verify"]),
        (27, "smaller:2MB", "UTC", &all),
        (
            28,
            "from:shop subject:reset OR subject:verify",
            "UTC",
            &["Reset"],
        ),
        (29, "(from:a OR from:b) -tag:spam", "UTC", &["Verify"]),
        (
            30,
            "-\"newsletter\"",
            "UTC",
            &["Order confirmed", "Reset", "Verify"],
        ),
        (31, r#""say \"hi\" now""#, "UTC", &["News"]),
        (32, "", "UTC", &all),
    ];
    for (row, q, tz, expected) in rows {
        assert_eq!(found(&store, q, tz).await, expected, "row {row}: {q}");
    }
}

#[tokio::test]
async fn the_invalid_rows_of_the_test_table_are_invalid_queries() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path()).await;
    let rows = [
        (33, "subject:\"unclosed", 8, 9),
        (34, "form:alice", 0, 4),
        (35, "https://shop.test", 0, 5),
        (36, "is:starred", 3, 7),
        (37, "after:soon", 6, 4),
        (38, "larger:5x", 7, 2),
        (39, "tag:check*", 9, 1),
        (40, "from:", 5, 0),
        (41, "a OR", 4, 0),
        (42, "OR a", 0, 2),
        (43, "(a b", 0, 1),
        (44, "a)", 1, 1),
        (45, "-", 1, 0),
    ];
    for (row, q, at, len) in rows {
        match store.messages(None, &search(q, "UTC"), None, 50).await {
            Err(StoreError::InvalidQuery {
                position, length, ..
            }) => assert_eq!((position, length), (at, len), "row {row}: {q}"),
            other => panic!("row {row}: {q} gave {other:?}"),
        }
    }
}

#[tokio::test]
async fn a_search_can_be_limited_to_one_inbox() {
    let dir = tempfile::tempdir().unwrap();
    let store = corpus(dir.path()).await;
    let in_inbox = async |name: &str, q: &str| {
        let page = store
            .messages(Some(&inbox(name)), &search(q, "UTC"), None, 50)
            .await
            .unwrap();
        assert_eq!(page.total as usize, page.items.len());
        page.items
            .into_iter()
            .map(|item| item.subject)
            .collect::<Vec<_>>()
    };
    assert_eq!(in_inbox("shop", "").await, ["Reset", "Order confirmed"]);
    assert_eq!(in_inbox("default", "to:bob").await, ["Verify"]);
    assert_eq!(in_inbox("shop", "-reset").await, ["Order confirmed"]);
    assert_eq!(in_inbox("nobody", "").await, [""; 0]);
    assert_eq!(in_inbox("nobody", "reset").await, [""; 0]);
    // Text without a token limits nothing, and FTS5 syntax in a query is literal.
    assert_eq!(in_inbox("shop", "& reset").await, ["Reset"]);
    assert_eq!(in_inbox("shop", "\"reset NOT password\"").await, [""; 0]);
}

#[tokio::test]
async fn trace_headers_stay_out_of_the_index_and_an_older_index_is_rebuilt() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path()).await;
    let raw = eml(
        &[
            "Received: from relay.test by mx.test",
            "DKIM-Signature: v=1; d=shop.test",
            "ARC-Seal: i=1; a=rsa-sha256",
            "From: alice@shop.test",
            "Subject: Traced",
            "X-Mailer: Laravel",
        ],
        "Hi",
    );
    store
        .commit(message("default", "2026-11-29T09:00:00Z", raw))
        .await
        .unwrap();
    assert_eq!(subjects(&store, None, "header:X-Mailer").await, ["Traced"]);
    assert_eq!(subjects(&store, None, "header:Received").await, [""; 0]);
    assert_eq!(subjects(&store, None, "header:ARC-Seal").await, [""; 0]);

    // An index from before the change: the row still holds its Received line.
    execute(
        dir.path(),
        "DELETE FROM search WHERE rowid = 1; \
         INSERT INTO search (rowid, inbox, subject, headers) \
         VALUES (1, 'i1', 'Traced', 'Received: from relay.test'); \
         PRAGMA user_version = 0",
    )
    .await;
    assert_eq!(subjects(&store, None, "header:Received").await, ["Traced"]);
    store.close().await;

    let store = open(dir.path()).await;
    assert_eq!(subjects(&store, None, "header:Received").await, [""; 0]);
    assert_eq!(subjects(&store, None, "header:X-Mailer").await, ["Traced"]);
    assert_eq!(subjects(&store, None, "from:alice").await, ["Traced"]);
}
