//! Commit, read back, paging and the guards, on a real database file in a temp dir.

mod common;

use common::{at, eml, execute, inbox, message, open, search, send, subjects};
use mailroom_api::Address;
use mailroom_store::{Envelope, Stats, Store, StoreError, StoreOptions, Tuning};

#[tokio::test]
async fn a_committed_message_reads_back_with_its_summary_and_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path()).await;
    let raw = eml(
        &[
            "From: Shop <noreply@shop.test>",
            "To: qa+smoke@example.test",
            "Subject: Welcome",
            "Date: Sat, 28 Nov 2026 16:40:00 +0100",
            "Message-ID: <w1@shop.test>",
            "X-Tags: Nightly Build, smoke",
        ],
        "Hello there",
    );
    let mut incoming = message("shop", "2026-11-29T12:00:00.123Z", raw.clone());
    incoming.envelope = Envelope {
        mail_from: "noreply@shop.test".to_owned(),
        rcpt_to: vec![
            "qa+smoke@example.test".to_owned(),
            "audit@shop.test".to_owned(),
        ],
    };
    let committed = store.commit(incoming).await.unwrap();

    assert!(committed.inbox_created);
    assert_eq!((committed.total, committed.unread), (1, 1));
    let summary = &committed.summary;
    assert_eq!(summary.inbox, inbox("shop"));
    assert_eq!(summary.received_at, at("2026-11-29T12:00:00.123Z"));
    assert_eq!(summary.date, Some(at("2026-11-28T15:40:00Z")));
    assert_eq!(summary.message_id.as_deref(), Some("w1@shop.test"));
    assert_eq!(summary.snippet, "Hello there");
    assert_eq!(summary.size as usize, raw.len());
    assert_eq!(summary.tags, ["smoke", "nightly-build"]);
    let audit = Address {
        name: None,
        address: "audit@shop.test".to_owned(),
    };
    assert_eq!(summary.bcc, [audit]);
    assert!(!summary.read);

    // The list returns the same summary the commit did, and the bytes come back unchanged.
    let page = store
        .messages(Some(&inbox("shop")), &search("", "UTC"), None, 50)
        .await
        .unwrap();
    assert_eq!(page.items, std::slice::from_ref(summary));
    assert_eq!(store.raw(summary.id).await.unwrap(), Some(raw));
    assert_eq!(
        store
            .raw("01JDXK3M8Q2V7T5R9W4Y6Z0ABC".parse().unwrap())
            .await
            .unwrap(),
        None
    );

    let inboxes = store.inboxes().await.unwrap();
    assert_eq!(inboxes.len(), 1);
    assert_eq!(
        (
            inboxes[0].name.as_str(),
            inboxes[0].total,
            inboxes[0].unread
        ),
        ("shop", 1, 1)
    );
    assert_eq!(inboxes[0].latest_at, Some(summary.received_at));
    assert_eq!(inboxes[0].created_at, summary.received_at);
}

#[tokio::test]
async fn an_x_inbox_header_wins_over_the_session_inbox() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path()).await;
    let raw = eml(&["Subject: Routed", "X-Inbox: Shop Frontend"], "Hi");
    let committed = store
        .commit(message("shop", common::NOW, raw))
        .await
        .unwrap();
    assert_eq!(committed.summary.inbox, inbox("shop-frontend"));
    // A header that normalizes to nothing falls back to the session inbox.
    let raw = eml(&["Subject: Fallback", "X-Inbox: ---"], "Hi");
    let committed = store
        .commit(message("shop", common::NOW, raw))
        .await
        .unwrap();
    assert_eq!(committed.summary.inbox, inbox("shop"));
    send(&store, "default", common::NOW, "Plain").await;

    let names: Vec<String> = store
        .inboxes()
        .await
        .unwrap()
        .into_iter()
        .map(|inbox| inbox.name.to_string())
        .collect();
    assert_eq!(names, ["default", "shop", "shop-frontend"]);
}

#[tokio::test]
async fn lists_page_newest_first_with_a_cursor() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path()).await;
    // All in the same millisecond: ids still follow the commit order.
    for n in 1..=5 {
        send(&store, "shop", common::NOW, &format!("Mail {n}")).await;
    }
    let all = search("", "UTC");
    let first = store.messages(None, &all, None, 2).await.unwrap();
    let subjects_of = |page: &mailroom_api::Page<mailroom_api::MessageSummary>| {
        page.items
            .iter()
            .map(|item| item.subject.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(subjects_of(&first), ["Mail 5", "Mail 4"]);
    assert_eq!(first.total, 5);
    assert_eq!(first.next_cursor, Some(first.items[1].id));

    let second = store
        .messages(None, &all, first.next_cursor, 2)
        .await
        .unwrap();
    assert_eq!(subjects_of(&second), ["Mail 3", "Mail 2"]);
    let last = store
        .messages(None, &all, second.next_cursor, 2)
        .await
        .unwrap();
    assert_eq!(subjects_of(&last), ["Mail 1"]);
    assert_eq!((last.next_cursor, last.total), (None, 5));

    // A search pages the same way, and its total counts every match.
    let odd = search("subject:1 OR subject:3 OR subject:5", "UTC");
    let page = store.messages(None, &odd, None, 2).await.unwrap();
    assert_eq!(subjects_of(&page), ["Mail 5", "Mail 3"]);
    assert_eq!(page.total, 3);
    let page = store
        .messages(None, &odd, page.next_cursor, 2)
        .await
        .unwrap();
    assert_eq!(
        (subjects_of(&page), page.next_cursor),
        (vec!["Mail 1".to_owned()], None)
    );
}

#[tokio::test]
async fn mail_survives_a_restart_and_ids_keep_rising() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path()).await;
    let before = send(&store, "shop", common::NOW, "Before").await;
    store.close().await;
    assert!(matches!(
        store
            .commit(message("shop", common::NOW, eml(&[], "x")))
            .await,
        Err(StoreError::Closed)
    ));
    // A clean close leaves no write-ahead log behind.
    assert!(!dir.path().join("mailroom.db-wal").exists());

    let store = open(dir.path()).await;
    // The clock has not moved, as under the frozen dev clock.
    let after = send(&store, "shop", common::NOW, "After").await;
    assert!(!after.inbox_created);
    assert!(after.summary.id > before.summary.id);
    assert_eq!(subjects(&store, None, "").await, ["After", "Before"]);
    let Stats {
        inbox_count,
        message_count,
        db_bytes,
    } = store.stats().await.unwrap();
    assert_eq!((inbox_count, message_count), (1, 2));
    assert!(db_bytes > 0);
}

#[tokio::test]
async fn a_database_from_a_newer_mailroom_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    open(dir.path()).await.close().await;
    execute(
        dir.path(),
        "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) \
         VALUES (9999, 'from the future', 1, x'00', 0)",
    )
    .await;
    let error = Store::open(dir.path(), StoreOptions::default())
        .await
        .unwrap_err();
    assert!(matches!(error, StoreError::NewerDatabase { version: 9999 }));
    assert!(error.to_string().contains("newer Mailroom"));
}

#[tokio::test]
async fn a_disk_below_the_reserve_refuses_ingest() {
    let dir = tempfile::tempdir().unwrap();
    let options = StoreOptions {
        disk_reserve_bytes: u64::MAX,
        ..StoreOptions::default()
    };
    let store = Store::open(dir.path(), options).await.unwrap();
    let refused = store
        .commit(message("shop", common::NOW, eml(&[], "x")))
        .await;
    assert!(matches!(refused, Err(StoreError::InsufficientStorage)));
    assert!(store.inboxes().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_full_ingest_queue_is_busy() {
    let dir = tempfile::tempdir().unwrap();
    let options = StoreOptions {
        disk_reserve_bytes: 0,
        tuning: Tuning {
            queue_bytes: 4 * 1024,
            ..Tuning::default()
        },
    };
    let store = Store::open(dir.path(), options).await.unwrap();
    let body = "x".repeat(3 * 1024);
    let big = || message("shop", common::NOW, eml(&["Subject: Big"], &body));
    // The first message holds 4 KiB of the queue until its commit, so the second finds it full.
    let (first, second) = tokio::join!(store.commit(big()), store.commit(big()));
    assert!(first.is_ok());
    assert!(matches!(second, Err(StoreError::Busy)));
    // A message larger than the whole queue still passes when it is alone.
    let huge = message(
        "shop",
        common::NOW,
        eml(&["Subject: Huge"], &"y".repeat(64 * 1024)),
    );
    assert!(store.commit(huge).await.is_ok());
    assert_eq!(subjects(&store, None, "").await, ["Huge", "Big"]);
}

#[tokio::test]
async fn messages_that_commit_together_keep_their_own_tags_and_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path()).await;
    // Twenty at once land in one or two transactions. Every third message has tags.
    let mut commits = tokio::task::JoinSet::new();
    for n in 0..20 {
        let store = store.clone();
        let tags = format!("X-Tags: tag-{n}, both");
        let mut headers = vec![format!("Subject: Mail {n}")];
        headers.extend((n % 3 == 0).then_some(tags));
        let headers: Vec<&str> = headers.iter().map(String::as_str).collect();
        let raw = eml(&headers, &format!("Body {n}"));
        commits.spawn(async move {
            store
                .commit(message("shop", common::NOW, raw))
                .await
                .unwrap()
        });
    }
    commits.join_all().await;

    let page = store
        .messages(None, &search("", "UTC"), None, 50)
        .await
        .unwrap();
    assert_eq!(page.items.len(), 20);
    for item in page.items {
        let n: u32 = item.subject.trim_start_matches("Mail ").parse().unwrap();
        let expected = match n % 3 {
            0 => vec![format!("tag-{n}"), "both".to_owned()],
            _ => Vec::new(),
        };
        assert_eq!(item.tags, expected, "tags of {}", item.subject);
        assert_eq!(item.snippet, format!("Body {n}"));
        let raw = String::from_utf8(store.raw(item.id).await.unwrap().unwrap()).unwrap();
        assert!(
            raw.contains(&format!("Body {n}\r\n")),
            "raw of {}",
            item.subject
        );
        assert_eq!(
            subjects(&store, None, &format!("\"Body {n}\"")).await,
            [item.subject]
        );
    }
    assert_eq!(subjects(&store, None, "tag:both").await.len(), 7);
}

#[cfg(unix)]
#[tokio::test]
async fn a_data_dir_the_store_creates_is_private_and_an_existing_one_keeps_its_mode() {
    use std::os::unix::fs::PermissionsExt as _;
    let mode =
        |path: &std::path::Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    let tmp = tempfile::tempdir().unwrap();

    let created = tmp.path().join("made");
    open(&created).await.close().await;
    assert_eq!(mode(&created), 0o700);

    let existing = tmp.path().join("existing");
    std::fs::create_dir(&existing).unwrap();
    std::fs::set_permissions(&existing, std::fs::Permissions::from_mode(0o755)).unwrap();
    open(&existing).await.close().await;
    assert_eq!(mode(&existing), 0o755);
}
