//! Extraction results in the store, and the windows wait and assert read through.

mod common;

use common::{at, eml, inbox, message, open, scalar, search, send};
use mailroom_api::extract::{Extract, LinkKind};
use mailroom_store::{Order, Retention, Since, Store, Window};

const RESET: &str = "Reset your password: https://shop.test/reset/abcdefghijklmnop\r\n\
    Your code is 482913.";

async fn send_body(
    store: &Store,
    received_at: &str,
    subject: &str,
    body: &str,
) -> mailroom_api::Id {
    let raw = eml(&[&format!("Subject: {subject}")], body);
    store
        .commit(message("shop", received_at, raw))
        .await
        .unwrap()
        .summary
        .id
}

fn window(since: Since) -> Window {
    Window {
        since,
        between: None,
        extract: Extract::None,
    }
}

async fn subjects(store: &Store, q: &str, window: Window, order: Order) -> Vec<String> {
    store
        .matches(&inbox("shop"), &search(q, "UTC"), &window, order, 10)
        .await
        .unwrap()
        .into_iter()
        .map(|found| found.summary.subject)
        .collect()
}

#[tokio::test]
async fn links_codes_and_counts_are_stored_at_ingest() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path()).await;
    let raw = eml(&["Subject: Reset"], RESET);
    let committed = store
        .commit(message("shop", "2026-11-29T11:00:00Z", raw))
        .await
        .unwrap();
    assert_eq!(
        (committed.summary.link_count, committed.summary.code_count),
        (1, 1)
    );
    let id = committed.summary.id;
    let extracted = store.extraction(id).await.unwrap().unwrap();
    assert_eq!(extracted.links[0].kind, LinkKind::Reset);
    assert_eq!(extracted.primary_code(), Some("482913"));

    let listed = &store
        .messages(None, &search("has:link has:code", "UTC"), None, 10)
        .await
        .unwrap()
        .items;
    assert_eq!(listed.len(), 1);
    assert_eq!((listed[0].link_count, listed[0].code_count), (1, 1));

    // A message without links or codes has empty lists and no extraction row.
    let plain = send(&store, "shop", "2026-11-29T11:01:00Z", "Plain")
        .await
        .summary
        .id;
    let empty = store.extraction(plain).await.unwrap().unwrap();
    assert!(empty.links.is_empty() && empty.codes.is_empty());
    assert_eq!(
        scalar(dir.path(), "SELECT count(*) FROM message_extract").await,
        1
    );
    assert!(store.extraction(ulid_after(plain)).await.unwrap().is_none());

    // Deleting a message takes its extraction with it.
    let one = Retention {
        max_messages: Some(1),
        max_age_hours: None,
    };
    store
        .set_retention(&inbox("shop"), one, at(common::NOW))
        .await
        .unwrap();
    store.retain(at(common::NOW)).await.unwrap();
    assert_eq!(
        scalar(dir.path(), "SELECT count(*) FROM message_extract").await,
        0
    );
}

#[tokio::test]
async fn windows_select_by_arrival_extraction_and_id_range() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path()).await;
    let first = send_body(&store, "2026-11-29T10:00:00Z", "First", "Hello").await;
    let second = send_body(&store, "2026-11-29T10:05:00Z", "Second", RESET).await;
    let third = send_body(
        &store,
        "2026-11-29T10:10:00Z",
        "Third",
        "Your code is 739104",
    )
    .await;

    let all = window(Since::All);
    assert_eq!(
        subjects(&store, "", all, Order::Oldest).await,
        ["First", "Second", "Third"]
    );
    assert_eq!(
        subjects(&store, "", all, Order::Newest).await,
        ["Third", "Second", "First"]
    );
    assert_eq!(
        subjects(&store, "", window(Since::After(first)), Order::Oldest).await,
        ["Second", "Third"]
    );
    let from = window(Since::From(at("2026-11-29T10:05:00Z")));
    assert_eq!(
        subjects(&store, "", from, Order::Oldest).await,
        ["Second", "Third"]
    );
    // Text queries run from the index and take the same bounds.
    assert_eq!(
        subjects(&store, "code", window(Since::After(second)), Order::Oldest).await,
        ["Third"]
    );

    let code = Window {
        extract: Extract::Code,
        ..all
    };
    assert_eq!(
        subjects(&store, "", code, Order::Oldest).await,
        ["Second", "Third"]
    );
    let link = Window {
        extract: Extract::Link,
        ..all
    };
    let found = store
        .matches(&inbox("shop"), &search("", "UTC"), &link, Order::Oldest, 10)
        .await
        .unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(
        found[0].primary_link.as_deref(),
        Some("https://shop.test/reset/abcdefghijklmnop")
    );
    assert_eq!(found[0].primary_code.as_deref(), Some("482913"));

    let between = Window {
        between: Some((second, third)),
        ..all
    };
    assert_eq!(
        subjects(&store, "", between, Order::Oldest).await,
        ["Second", "Third"]
    );
    let count = store
        .count_matches(
            &inbox("shop"),
            &search("", "UTC"),
            &window(Since::After(first)),
        )
        .await
        .unwrap();
    assert_eq!(count, 2);
    let other = store
        .count_matches(&inbox("other"), &search("", "UTC"), &all)
        .await
        .unwrap();
    assert_eq!(other, 0);
}

/// An id that no message has.
fn ulid_after(id: mailroom_api::Id) -> mailroom_api::Id {
    mailroom_api::Id::from_ulid(id.as_ulid().increment().unwrap())
}
