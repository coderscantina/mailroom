//! Inbox settings through the store: a patch replaces the keys it holds, and the chaos
//! triggers are known from memory, also after a restart.

mod common;

use common::{at, inbox, open, send};
use mailroom_api::{ChaosSettings, ChaosTrigger, InboxPatch};

#[tokio::test]
async fn a_patch_replaces_the_keys_it_holds_and_chaos_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path()).await;
    let now = at(common::NOW);
    let shop = inbox("shop");
    assert!(store.inbox(&shop).await.unwrap().is_none());

    // A patch on an unknown name creates the inbox with the defaults for the other keys.
    let rcpt = ChaosSettings {
        rcpt_to: Some(ChaosTrigger {
            code: 451,
            probability: 100,
        }),
        ..ChaosSettings::default()
    };
    let patch = InboxPatch {
        max_messages: Some(Some(2)),
        chaos: Some(rcpt),
        ..InboxPatch::default()
    };
    let (patched, created) = store.patch_inbox(&shop, patch, now).await.unwrap();
    assert!(created);
    assert!(patched.summary.chaos);
    let settings = patched.settings;
    assert_eq!(
        (
            settings.max_messages,
            settings.max_age_hours,
            settings.plus_address_tags
        ),
        (Some(2), Some(168), true)
    );
    assert_eq!(store.chaos(&shop), rcpt);
    assert_eq!(store.chaos(&inbox("other")), ChaosSettings::default());

    // The new cap holds from the next commit.
    for subject in ["One", "Two", "Three"] {
        send(&store, "shop", common::NOW, subject).await;
    }
    assert_eq!(store.inbox(&shop).await.unwrap().unwrap().summary.total, 2);

    // Later patches keep what they do not name. Null turns a cap off.
    let patch = InboxPatch {
        max_age_hours: Some(None),
        plus_address_tags: Some(false),
        ..InboxPatch::default()
    };
    let (patched, created) = store.patch_inbox(&shop, patch, now).await.unwrap();
    assert!(!created);
    assert_eq!(patched.settings.max_messages, Some(2));
    assert_eq!(patched.settings.max_age_hours, None);
    assert!(!patched.settings.plus_address_tags);
    assert_eq!(patched.settings.chaos, rcpt);

    // A restart reads the triggers back.
    store.close().await;
    let store = open(dir.path()).await;
    assert_eq!(store.chaos(&shop), rcpt);
    assert!(store.inboxes().await.unwrap()[0].chaos);

    // A trigger at 0 percent is stored and counts as off, and deleting the inbox ends it.
    let silent = ChaosSettings {
        auth: Some(ChaosTrigger {
            code: 535,
            probability: 0,
        }),
        ..ChaosSettings::default()
    };
    let patch = InboxPatch {
        chaos: Some(silent),
        ..InboxPatch::default()
    };
    let (patched, _) = store.patch_inbox(&shop, patch, now).await.unwrap();
    assert_eq!(patched.settings.chaos, silent);
    assert!(!patched.summary.chaos);
    store
        .patch_inbox(
            &shop,
            InboxPatch {
                chaos: Some(rcpt),
                ..InboxPatch::default()
            },
            now,
        )
        .await
        .unwrap();
    store.delete_inbox(&shop).await.unwrap();
    assert_eq!(store.chaos(&shop), ChaosSettings::default());
}
