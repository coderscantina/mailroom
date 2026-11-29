//! Reading one message and changing stored mail: detail, parts, the viewer's HTML, the read
//! flag, deletes and deleting an inbox.

mod common;

use common::{inbox, message, open, search, send, subjects};
use mailroom_api::Disposition;
use mailroom_store::{Select, Store, StoreOptions, Tuning};

fn fixture(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/../../fixtures/mail/{name}.eml",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(path).unwrap()
}

fn by_search(q: &str, inbox_name: Option<&str>) -> Select {
    Select::Search {
        search: search(q, "UTC"),
        inbox: inbox_name.map(inbox),
    }
}

async fn counts(store: &Store, name: &str) -> (u32, u32) {
    let inboxes = store.inboxes().await.unwrap();
    let found = inboxes
        .iter()
        .find(|item| item.name == inbox(name))
        .unwrap();
    (found.total, found.unread)
}

#[tokio::test]
async fn the_detail_carries_bodies_headers_parts_and_attachments() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path()).await;
    let raw = fixture("related-cid-images");
    let id = store
        .commit(message("billing", "2026-11-29T12:00:00Z", raw))
        .await
        .unwrap()
        .summary
        .id;

    let detail = store.detail(id).await.unwrap().unwrap();
    assert_eq!(detail.summary.subject, "Your usage in November");
    assert_eq!(
        detail.text.as_deref(),
        Some("Your monthly usage is below.\r\n")
    );
    assert!(detail.html.unwrap().contains("cid:logo@example.com"));
    assert_eq!(detail.headers[0].name, "From");
    let root = &detail.parts[0];
    assert_eq!((root.part.as_str(), root.children.len()), ("0", 3));
    assert_eq!(root.children[1].disposition, Some(Disposition::Inline));
    let inline: Vec<_> = detail
        .attachments
        .iter()
        .map(|a| (a.part.as_str(), a.inline))
        .collect();
    assert_eq!(inline, [("2", true), ("3", true)]);

    let logo = store.part(id, "2").await.unwrap().unwrap();
    assert_eq!(logo.content_type, "image/png");
    assert_eq!(logo.filename.as_deref(), Some("logo.png"));
    assert_eq!(&logo.bytes[1..4], b"PNG");
    assert!(store.part(id, "0").await.unwrap().is_none());
    assert!(store.part(id, "9").await.unwrap().is_none());

    let html = store.html(id).await.unwrap().unwrap();
    assert!(html.contains(r#"src="data:image/png;base64,iVBORw0KGgo"#));
    assert!(html.contains(r#"src="data:image/gif;base64,R0lGOD"#));
    assert!(!html.contains("cid:"));

    let plain = store
        .commit(message(
            "billing",
            "2026-11-29T12:01:00Z",
            fixture("plain-text"),
        ))
        .await
        .unwrap()
        .summary
        .id;
    assert!(store.html(plain).await.unwrap().is_none());
    assert_eq!(store.latest(None).await.unwrap(), Some(plain));
    assert_eq!(store.latest(Some(&inbox("nope"))).await.unwrap(), None);
}

#[tokio::test]
async fn the_read_flag_changes_by_ids_and_by_query_and_keeps_the_counts() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path()).await;
    let a = send(
        &store,
        "shop",
        "2026-11-29T10:00:00Z",
        "Reset your password",
    )
    .await;
    send(&store, "shop", "2026-11-29T10:01:00Z", "Welcome").await;
    send(&store, "auth", "2026-11-29T10:02:00Z", "Reset code").await;

    let changed = store
        .set_read(Select::Ids(vec![a.summary.id]), true)
        .await
        .unwrap();
    assert_eq!(changed.len(), 1);
    assert_eq!((changed[0].total, changed[0].unread), (2, 1));
    // Marking it again changes nothing.
    let again = store
        .set_read(Select::Ids(vec![a.summary.id]), true)
        .await
        .unwrap();
    assert!(again.is_empty());

    let changed = store
        .set_read(by_search("reset", None), true)
        .await
        .unwrap();
    let inboxes: Vec<_> = changed.iter().map(|change| change.inbox.as_str()).collect();
    assert_eq!(inboxes, ["auth"]);
    assert_eq!(counts(&store, "shop").await, (2, 1));
    assert_eq!(counts(&store, "auth").await, (1, 0));

    store
        .set_read(by_search("", Some("shop")), false)
        .await
        .unwrap();
    assert_eq!(counts(&store, "shop").await, (2, 2));
    assert_eq!(subjects(&store, None, "is:unread").await.len(), 2);
}

#[tokio::test]
async fn deletes_by_query_go_in_batches_and_keep_the_counts() {
    let dir = tempfile::tempdir().unwrap();
    let options = StoreOptions {
        disk_reserve_bytes: 0,
        tuning: Tuning {
            purge_batch: 5,
            ..Tuning::default()
        },
    };
    let store = Store::open(dir.path(), options).await.unwrap();
    for minute in 0..12 {
        let at = format!("2026-11-29T10:{minute:02}:00Z");
        send(&store, "shop", &at, &format!("Order {minute}")).await;
    }
    let kept = send(&store, "other", "2026-11-29T11:00:00Z", "Order kept").await;

    let deleted = store
        .delete(by_search("order", Some("shop")))
        .await
        .unwrap();
    assert_eq!(deleted[0].ids.len(), 12);
    assert_eq!(counts(&store, "shop").await, (0, 0));
    assert_eq!(subjects(&store, None, "").await, ["Order kept"]);

    let gone = store
        .delete(Select::Ids(vec![kept.summary.id]))
        .await
        .unwrap();
    assert_eq!(gone[0].ids, [kept.summary.id]);
    assert!(store.detail(kept.summary.id).await.unwrap().is_none());
}

#[tokio::test]
async fn deleting_an_inbox_removes_it_with_its_mail() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path()).await;
    send(&store, "shop", "2026-11-29T10:00:00Z", "One").await;
    send(&store, "shop", "2026-11-29T10:01:00Z", "Two").await;
    send(&store, "auth", "2026-11-29T10:02:00Z", "Three").await;

    let change = store.delete_inbox(&inbox("shop")).await.unwrap().unwrap();
    assert_eq!(change.ids.len(), 2);
    let names: Vec<_> = store
        .inboxes()
        .await
        .unwrap()
        .into_iter()
        .map(|i| i.name)
        .collect();
    assert_eq!(names, [inbox("auth")]);
    assert!(store.delete_inbox(&inbox("shop")).await.unwrap().is_none());

    // The next message to that name creates the inbox again.
    let again = send(&store, "shop", "2026-11-29T10:03:00Z", "Four").await;
    assert!(again.inbox_created);
    assert_eq!(counts(&store, "shop").await, (1, 1));
}
