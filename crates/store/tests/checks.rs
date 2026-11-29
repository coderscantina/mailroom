//! The cached HTML and link checks.

mod common;

use common::{at, eml, execute, message, open, scalar};
use mailroom_api::check::{LinkCheck, LinkError};
use mailroom_store::Select;

const HTML: &str = "Content-Type: text/html; charset=utf-8";

#[tokio::test]
async fn the_html_check_is_computed_once_and_again_when_its_version_changes() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path()).await;
    let raw = eml(
        &["Subject: Hi", HTML],
        "<div style=\"display:flex\">Hi</div>",
    );
    let id = store
        .commit(message("shop", "2026-11-29T10:00:00Z", raw))
        .await
        .unwrap()
        .summary
        .id;

    let first = store.html_check(id).await.unwrap().unwrap();
    assert!(
        first
            .issues
            .iter()
            .any(|issue| issue.feature == "css-display-flex")
    );
    // A stored report is read back as it is, so a changed one shows it came from the cache.
    execute(
        dir.path(),
        "UPDATE message_checks SET html = replace(html, 'cb8109c3', 'cached')",
    )
    .await;
    let cached = store.html_check(id).await.unwrap().unwrap();
    assert!(cached.dataset_revision.starts_with("cached"));
    execute(dir.path(), "UPDATE message_checks SET html_version = 'old'").await;
    assert_eq!(store.html_check(id).await.unwrap().unwrap(), first);

    let text = eml(&["Subject: Plain"], "Hello");
    let plain = store
        .commit(message("shop", "2026-11-29T10:01:00Z", text))
        .await
        .unwrap()
        .summary
        .id;
    assert_eq!(store.html_check(plain).await.unwrap(), None);
}

#[tokio::test]
async fn a_link_check_is_kept_until_the_next_one_or_the_message_goes() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path()).await;
    let raw = eml(&["Subject: Hi"], "https://shop.test/ok");
    let id = store
        .commit(message("shop", "2026-11-29T10:00:00Z", raw))
        .await
        .unwrap()
        .summary
        .id;
    let never = store.link_check(id).await.unwrap().unwrap();
    assert!(never.items.is_empty() && never.checked_at.is_none());

    let result = LinkCheck {
        url: "https://shop.test/ok".into(),
        ok: false,
        status: None,
        final_url: None,
        redirects: Vec::new(),
        error: Some(LinkError::Dns),
        skipped: false,
        ms: 3,
    };
    let when = at("2026-11-29T10:05:00Z");
    store
        .save_link_check(id, std::slice::from_ref(&result), when)
        .await
        .unwrap();
    let saved = store.link_check(id).await.unwrap().unwrap();
    assert_eq!((saved.items, saved.checked_at), (vec![result], Some(when)));

    store.delete(Select::Ids(vec![id])).await.unwrap();
    assert_eq!(store.link_check(id).await.unwrap(), None);
    assert_eq!(
        scalar(dir.path(), "SELECT count(*) FROM message_checks").await,
        0
    );
}
