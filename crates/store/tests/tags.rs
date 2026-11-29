//! Tag rules at ingest, manual tag changes, tag counts and release records.

mod common;

use common::{at, eml, inbox, message, open, send};
use mailroom_api::{Id, Release, Rule, TagCount};
use mailroom_store::{Select, StoreError};

fn rule(q: &str, tags: &[&str]) -> Rule {
    Rule {
        q: q.to_owned(),
        tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
    }
}

#[tokio::test]
async fn rules_tag_the_next_matching_message_in_order() {
    let tmp = tempfile::tempdir().unwrap();
    let store = open(tmp.path()).await;
    let old = send(
        &store,
        "shop",
        "2026-11-29T10:00:00Z",
        "Reset your password",
    )
    .await;
    let rules = vec![
        // Free text runs through the search index inside the commit's transaction.
        rule("subject:reset", &["auth"]),
        // A later rule sees the tags of the rules before it.
        rule("tag:auth has:code", &["auth-code"]),
        rule("tag:auth", &["auth"]),
    ];
    let created = store
        .set_rules(&inbox("shop"), rules.clone(), at("2026-11-29T10:00:01Z"))
        .await
        .unwrap();
    assert!(!created);
    assert_eq!(
        store.rules(&inbox("shop")).await.unwrap(),
        Some(rules.clone())
    );

    let raw = eml(
        &["Subject: Reset your password", "X-Tags: mail"],
        "Your code is 482913",
    );
    let reset = store
        .commit(message("shop", "2026-11-29T10:01:00Z", raw))
        .await
        .unwrap();
    assert_eq!(reset.summary.tags, ["mail", "auth", "auth-code"]);
    let other = send(&store, "shop", "2026-11-29T10:02:00Z", "Your receipt").await;
    assert!(other.summary.tags.is_empty());
    // Another inbox runs its own rules, which it has none of.
    let elsewhere = send(&store, "auth", "2026-11-29T10:03:00Z", "Reset it").await;
    assert!(elsewhere.summary.tags.is_empty());

    // Saving rules never retags stored mail, and the list reads what ingest stored.
    let listed = common::subjects(&store, Some("shop"), "tag:auth").await;
    assert_eq!(listed, ["Reset your password"]);
    assert!(old.summary.tags.is_empty());

    // Rules survive a restart, and an unknown inbox has none.
    store.close().await;
    let store = open(tmp.path()).await;
    assert_eq!(store.rules(&inbox("shop")).await.unwrap(), Some(rules));
    assert_eq!(store.rules(&inbox("nobody")).await.unwrap(), None);
    let again = send(&store, "shop", "2026-11-29T10:04:00Z", "Reset again").await;
    assert_eq!(again.summary.tags, ["auth"]);
}

#[tokio::test]
async fn manual_tags_add_remove_and_refuse_more_than_32() {
    let tmp = tempfile::tempdir().unwrap();
    let store = open(tmp.path()).await;
    let raw = eml(&["Subject: Tagged", "X-Tags: a, b"], "Hi");
    let first = store
        .commit(message("shop", "2026-11-29T10:00:00Z", raw))
        .await
        .unwrap();
    let second = send(&store, "auth", "2026-11-29T10:01:00Z", "Plain").await;
    let ids = vec![first.summary.id, second.summary.id];

    let changes = store
        .set_tags(Select::Ids(ids.clone()), vec!["c".into()], vec!["a".into()])
        .await
        .unwrap();
    let changed: Vec<Id> = changes
        .iter()
        .flat_map(|change| change.ids.clone())
        .collect();
    assert_eq!(changed.len(), 2);
    assert_eq!(tags_of(&store, first.summary.id).await, ["b", "c"]);
    assert_eq!(tags_of(&store, second.summary.id).await, ["c"]);

    // Nothing to change is no change.
    let none = store
        .set_tags(Select::Ids(ids.clone()), vec!["c".into()], vec![])
        .await
        .unwrap();
    assert!(none.is_empty());

    let many: Vec<String> = (0..31).map(|n| format!("t{n}")).collect();
    let refused = store.set_tags(Select::Ids(ids), many, vec![]).await;
    assert!(matches!(refused, Err(StoreError::TooManyTags)));
    assert_eq!(tags_of(&store, first.summary.id).await, ["b", "c"]);

    let count = |name: &str, count| TagCount {
        name: name.to_owned(),
        count,
    };
    assert_eq!(
        store.tags(None).await.unwrap(),
        [count("b", 1), count("c", 2)]
    );
    assert_eq!(
        store.tags(Some(&inbox("auth"))).await.unwrap(),
        [count("c", 1)]
    );
}

#[tokio::test]
async fn releases_are_kept_on_the_message_until_it_goes() {
    let tmp = tempfile::tempdir().unwrap();
    let store = open(tmp.path()).await;
    let sent = send(&store, "shop", "2026-11-29T10:00:00Z", "Receipt").await;
    let id = sent.summary.id;
    let release = Release {
        id: Id::from_ulid(ulid::Ulid::generate()),
        at: at("2026-11-29T10:05:00Z"),
        to: vec!["qa@example.test".into()],
        from: None,
        subject_prefix: Some("[staging]".into()),
        ok: true,
        reply: "250 queued".into(),
    };
    assert!(store.record_release(id, release.clone()).await.unwrap());
    let detail = store.detail(id).await.unwrap().unwrap();
    assert_eq!(detail.releases, std::slice::from_ref(&release));

    store.delete(Select::Ids(vec![id])).await.unwrap();
    assert!(!store.record_release(id, release).await.unwrap());
}

async fn tags_of(store: &mailroom_store::Store, id: Id) -> Vec<String> {
    store.detail(id).await.unwrap().unwrap().summary.tags
}
