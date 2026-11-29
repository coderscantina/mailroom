//! Retention: the count cap at commit, both caps on the timed pass, and large purges.

mod common;

use common::{at, eml, inbox, message, open, send, subjects};
use mailroom_store::{Purged, Retention};
use tokio::task::JoinSet;

#[tokio::test]
async fn a_commit_keeps_the_inbox_within_its_count_cap() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path()).await;
    let caps = Retention {
        max_messages: Some(3),
        max_age_hours: None,
    };
    store
        .set_retention(&inbox("small"), caps, at(common::NOW))
        .await
        .unwrap();

    let mut ids = Vec::new();
    for n in 1..=5 {
        let committed = send(&store, "small", common::NOW, &format!("Mail {n}")).await;
        assert_eq!(committed.total, n.min(3));
        // From the fourth message on, each commit removes the oldest one.
        let expected: Vec<_> = ids
            .iter()
            .rev()
            .nth(2)
            .filter(|_| n > 3)
            .copied()
            .into_iter()
            .collect();
        assert_eq!(committed.deleted, expected, "commit {n}");
        ids.push(committed.summary.id);
    }
    assert_eq!(
        subjects(&store, Some("small"), "").await,
        ["Mail 5", "Mail 4", "Mail 3"]
    );
    // The deleted mail is gone from search and from the raw store too.
    assert_eq!(subjects(&store, None, "subject:\"Mail 1\"").await, [""; 0]);
    assert_eq!(store.raw(ids[0]).await.unwrap(), None);
    assert!(store.raw(ids[4]).await.unwrap().is_some());

    // Another inbox keeps the default cap of 1,000 and is not touched.
    send(&store, "other", common::NOW, "Kept").await;
    let inboxes = store.inboxes().await.unwrap();
    let counts: Vec<_> = inboxes
        .iter()
        .map(|i| (i.name.as_str(), i.total, i.unread))
        .collect();
    assert_eq!(counts, [("other", 1, 1), ("small", 3, 3)]);
}

#[tokio::test]
async fn the_timed_pass_deletes_mail_past_the_age_cap() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path()).await;
    // The default caps: 1,000 messages and 7 days.
    let old = send(&store, "aged", "2026-11-20T12:00:00Z", "Day 0").await;
    send(&store, "aged", "2026-11-23T12:00:00Z", "Day 3").await;
    send(&store, "aged", "2026-11-26T12:00:00Z", "Day 6").await;
    let forever = Retention {
        max_messages: Some(1000),
        max_age_hours: None,
    };
    store
        .set_retention(&inbox("forever"), forever, at(common::NOW))
        .await
        .unwrap();
    send(&store, "forever", "2026-01-01T00:00:00Z", "Ancient").await;

    // Exactly seven days later the first message is still within the cap.
    assert_eq!(store.retain(at("2026-11-27T12:00:00Z")).await.unwrap(), []);
    let purged = store.retain(at("2026-11-27T12:00:00.001Z")).await.unwrap();
    assert_eq!(
        purged,
        [Purged {
            inbox: inbox("aged"),
            ids: vec![old.summary.id],
            total: 2,
            unread: 2,
        }]
    );
    assert_eq!(subjects(&store, Some("aged"), "").await, ["Day 6", "Day 3"]);
    assert_eq!(
        store.retain(at("2026-11-27T12:00:00.001Z")).await.unwrap(),
        []
    );

    // A year on, everything with an age cap is gone and the inbox without one is not.
    store.retain(at("2027-11-27T12:00:00Z")).await.unwrap();
    let inboxes = store.inboxes().await.unwrap();
    let counts: Vec<_> = inboxes
        .iter()
        .map(|i| (i.name.as_str(), i.total, i.latest_at))
        .collect();
    assert_eq!(
        counts,
        [
            ("aged", 0, None),
            ("forever", 1, Some(at("2026-01-01T00:00:00Z")))
        ]
    );
}

#[tokio::test]
async fn a_large_purge_runs_in_batches_until_the_inbox_fits() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path()).await;
    let unlimited = Retention {
        max_messages: None,
        max_age_hours: None,
    };
    store
        .set_retention(&inbox("bulk"), unlimited, at(common::NOW))
        .await
        .unwrap();
    // Waves of 100 at once, so the writer commits them in batches without filling its queue.
    let mut newest = None;
    for wave in 0..13 {
        let mut commits = JoinSet::new();
        for n in 0..100 {
            let store = store.clone();
            let raw = eml(&[&format!("Subject: Bulk {wave}-{n}")], "Hello");
            commits.spawn(async move {
                store
                    .commit(message("bulk", common::NOW, raw))
                    .await
                    .unwrap()
            });
        }
        let ids = commits.join_all().await.into_iter().map(|c| c.summary.id);
        newest = newest.max(ids.max());
    }

    let capped = Retention {
        max_messages: Some(100),
        max_age_hours: None,
    };
    store
        .set_retention(&inbox("bulk"), capped, at(common::NOW))
        .await
        .unwrap();
    let purged = store.retain(at(common::NOW)).await.unwrap();
    assert_eq!(purged.len(), 1);
    assert_eq!(
        (purged[0].ids.len(), purged[0].total, purged[0].unread),
        (1200, 100, 100)
    );
    assert!(purged[0].ids.is_sorted());

    let page = store
        .messages(Some(&inbox("bulk")), &common::search("", "UTC"), None, 500)
        .await
        .unwrap();
    assert_eq!((page.total, page.items.len()), (100, 100));
    assert_eq!(Some(page.items[0].id), newest);
    assert!(
        page.items
            .iter()
            .all(|item| !purged[0].ids.contains(&item.id))
    );
}

#[tokio::test]
async fn an_idle_store_gives_the_space_of_deleted_mail_back() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path()).await;
    // Bodies that do not compress, 40 KB each.
    let mut noise = fastrand::Rng::with_seed(1);
    for n in 0..100 {
        let body: String = std::iter::repeat_with(|| noise.alphanumeric())
            .take(40_000)
            .collect();
        let raw = eml(&[&format!("Subject: Big {n}")], &body);
        store
            .commit(message("bulk", common::NOW, raw))
            .await
            .unwrap();
    }
    let capped = Retention {
        max_messages: Some(5),
        max_age_hours: None,
    };
    store
        .set_retention(&inbox("bulk"), capped, at(common::NOW))
        .await
        .unwrap();
    assert_eq!(
        store.retain(at(common::NOW)).await.unwrap()[0].ids.len(),
        95
    );
    // A restart writes everything into the database file, free pages included.
    store.close().await;
    let size = || {
        std::fs::metadata(dir.path().join("mailroom.db"))
            .unwrap()
            .len()
    };
    let full = size();
    assert!(full > 3_000_000, "the database is {full} bytes");

    // A pass that finds nothing to delete and no new mail starts the vacuum. It runs in
    // steps after the pass has answered, until the free list is empty.
    let store = open(dir.path()).await;
    assert_eq!(store.retain(at(common::NOW)).await.unwrap(), []);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while common::scalar(dir.path(), "PRAGMA freelist_count").await > 0 {
        assert!(
            std::time::Instant::now() < deadline,
            "the vacuum did not finish"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    store.close().await;
    assert!(
        size() < full / 4,
        "the database shrank from {full} to {} bytes",
        size()
    );
}
