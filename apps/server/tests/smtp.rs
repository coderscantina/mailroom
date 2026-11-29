//! Ingest over real TCP with lettre as the client: the fixture corpus, inbox routing, live
//! events, and the replies that tell a sender to retry.

mod common;

use std::path::{Path, PathBuf};

use common::{Server, eml, send};
use lettre::transport::smtp::authentication::Mechanism;
use mailroom_server::clock::Clock;
use mailroom_server::hub::Event;
use serde_json::{Value, json};

/// See `crates/mail/tests/corpus.rs`: these three expectations read the zone `-0000` as the
/// local zone of the machine that wrote them. The header's UTC time is checked instead.
const DATES_READ_AS_LOCAL_TIME: [(&str, &str); 3] = [
    ("django-allauth-login-code-de", "2026-11-25T21:10:00Z"),
    ("django-allauth-verify-de", "2026-11-25T21:05:00Z"),
    ("django-password-reset", "2026-11-25T21:00:00Z"),
];

fn fixtures() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/mail");
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "eml"))
        .collect();
    files.sort();
    assert_eq!(files.len(), 45, "the corpus has 45 fixtures");
    files
}

/// Every address of the expected `to`, `cc` and `bcc`, which become the envelope recipients.
fn recipients(summary: &Value) -> Vec<String> {
    ["to", "cc", "bcc"]
        .iter()
        .flat_map(|field| summary[field].as_array().unwrap())
        .map(|address| address["address"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn every_fixture_ingests_over_smtp_to_its_expected_summary() {
    let server = Server::start(Clock::system(), &[]).await;
    let mailer = server.mailer(None);
    let mut failures = Vec::new();
    for path in fixtures() {
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let raw = std::fs::read(&path).unwrap();
        let expect: Value =
            serde_json::from_slice(&std::fs::read(path.with_extension("expect.json")).unwrap())
                .unwrap();
        let mut expected = expect["summary"].clone();
        let to = recipients(&expected);
        let to: Vec<&str> = to.iter().map(String::as_str).collect();
        let id = send(&mailer, "bounce@example.test", &to, &raw)
            .await
            .unwrap();

        let stored = server.messages(None).await;
        let summary = stored.iter().find(|summary| summary.id == id).unwrap();
        let mut actual = serde_json::to_value(summary).unwrap();

        // Links and codes are milestone 05. Id, arrival time and read flag are not in the
        // expectation.
        for field in ["link_count", "code_count"] {
            expected.as_object_mut().unwrap().remove(field);
        }
        for field in ["link_count", "code_count", "id", "received_at", "read"] {
            actual.as_object_mut().unwrap().remove(field);
        }
        actual["date"] = match actual["date"].as_str() {
            Some(date) => json!(date.replace(".000Z", "Z")),
            None => Value::Null,
        };
        if let Some((_, date)) = DATES_READ_AS_LOCAL_TIME.iter().find(|(n, _)| *n == name) {
            expected["date"] = json!(date);
        }
        // SMTP carries lines, so a file that does not end in a line break arrives with one.
        if !raw.ends_with(b"\r\n") {
            expected["size"] = json!(expected["size"].as_u64().unwrap() + 2);
        }
        if actual != expected {
            failures.push(format!(
                "{name}\n  expected {expected}\n  actual   {actual}"
            ));
        }
        // The stored bytes are the ones sent.
        let stored_raw = server.state.store.raw(id).await.unwrap().unwrap();
        let sent = if raw.ends_with(b"\r\n") {
            raw
        } else {
            [&raw[..], b"\r\n"].concat()
        };
        assert!(
            stored_raw == sent,
            "{name}: the raw bytes changed in transit"
        );
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[tokio::test]
async fn the_auth_username_picks_the_inbox_and_x_inbox_overrides_it() {
    let server = Server::start(Clock::system(), &[]).await;
    let mut events = server.state.hub.subscribe();
    let to = ["user@example.test"];
    let cases = [
        ("No auth", None, &[][..], "default"),
        ("Plain", Some(("shop", Mechanism::Plain)), &[], "shop"),
        (
            "Login",
            Some(("Shop Frontend", Mechanism::Login)),
            &[],
            "shop-frontend",
        ),
        (
            "Header over auth",
            Some(("shop", Mechanism::Plain)),
            &["X-Inbox: Billing"],
            "billing",
        ),
        ("Header alone", None, &["X-Inbox: billing"], "billing"),
    ];
    for (subject, auth, headers, inbox) in cases {
        let id = send(
            &server.mailer(auth),
            "app@example.test",
            &to,
            &eml(subject, headers),
        )
        .await
        .unwrap();
        let stored = server.messages(Some(inbox)).await;
        assert_eq!(stored[0].id, id, "{subject} belongs in {inbox}");
        assert_eq!(stored[0].subject, subject);
    }
    let inboxes = server.state.store.inboxes().await.unwrap();
    let totals: Vec<_> = inboxes
        .iter()
        .map(|i| (i.name.as_str(), i.total, i.unread))
        .collect();
    assert_eq!(
        totals,
        [
            ("billing", 2, 2),
            ("default", 1, 1),
            ("shop", 1, 1),
            ("shop-frontend", 1, 1)
        ]
    );

    // The hub heard about each commit: a new inbox once, every message, and the counts.
    let mut created = Vec::new();
    let mut added = Vec::new();
    let mut counts = Vec::new();
    while let Ok(published) = events.try_recv() {
        match &published.event {
            Event::InboxCreated { inbox } => created.push(inbox.to_string()),
            Event::MessageAdded(summary) => added.push(summary.subject.clone()),
            Event::InboxCounts { inbox, total, .. } => counts.push((inbox.to_string(), *total)),
            other => panic!("unexpected event {other:?}"),
        }
    }
    assert_eq!(created, ["default", "shop", "shop-frontend", "billing"]);
    assert_eq!(
        added,
        [
            "No auth",
            "Plain",
            "Login",
            "Header over auth",
            "Header alone"
        ]
    );
    assert_eq!(counts[0], ("default".to_owned(), 1));
}

#[tokio::test]
async fn a_sender_is_told_to_retry_when_the_disk_is_below_the_reserve() {
    // No disk has 8 EiB free, so every message is refused.
    let server = Server::start(Clock::system(), &["--disk-reserve", "8589934592GB"]).await;
    let error = send(
        &server.mailer(None),
        "app@example.test",
        &["user@example.test"],
        &eml("Full", &[]),
    )
    .await
    .unwrap_err();
    assert!(error.contains("452") || error.contains("4.3.1"), "{error}");
    assert!(server.messages(None).await.is_empty());
}

#[tokio::test]
async fn the_size_and_recipient_limits_come_from_the_settings() {
    let server = Server::start(
        Clock::system(),
        &["--max-message-size", "2k", "--max-recipients", "2"],
    )
    .await;
    let mailer = server.mailer(None);
    let big = eml("Big", &[&format!("X-Padding: {}", "x".repeat(3000))]);
    let error = send(&mailer, "app@example.test", &["user@example.test"], &big)
        .await
        .unwrap_err();
    assert!(error.contains("552") || error.contains("5.3.4"), "{error}");
    let three = ["a@example.test", "b@example.test", "c@example.test"];
    let error = send(&mailer, "app@example.test", &three, &eml("Many", &[]))
        .await
        .unwrap_err();
    assert!(error.contains("452") || error.contains("4.5.3"), "{error}");
    send(&mailer, "app@example.test", &three[..2], &eml("Fits", &[]))
        .await
        .unwrap();
    let stored = server.messages(None).await;
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].subject, "Fits");
}

/// Retention with a clock the test moves. Run with `--features dev-clock`.
#[cfg(feature = "dev-clock")]
#[tokio::test]
async fn retention_keeps_each_inbox_within_its_count_and_age_caps() {
    use mailroom_api::{InboxName, Timestamp};
    use mailroom_server::ingest;
    use mailroom_store::Retention;

    let start: Timestamp = "2026-11-20T12:00:00Z".parse().unwrap();
    let days = |days: i64| Timestamp::from_millis(start.as_millis() + days * 86_400_000);
    let clock = Clock::frozen(start);
    let server = Server::start(clock.clone(), &[]).await;
    let to = ["user@example.test"];

    // The count cap: an inbox of three keeps the newest three.
    let small = InboxName::normalize("small").unwrap();
    let caps = Retention {
        max_messages: Some(3),
        max_age_hours: None,
    };
    server
        .state
        .store
        .set_retention(&small, caps, start)
        .await
        .unwrap();
    let mut events = server.state.hub.subscribe();
    let mailer = server.mailer(Some(("small", Mechanism::Plain)));
    let mut ids = Vec::new();
    for n in 1..=5 {
        ids.push(
            send(
                &mailer,
                "app@example.test",
                &to,
                &eml(&format!("Mail {n}"), &[]),
            )
            .await
            .unwrap(),
        );
    }
    let kept: Vec<_> = server
        .messages(Some("small"))
        .await
        .into_iter()
        .map(|m| m.subject)
        .collect();
    assert_eq!(kept, ["Mail 5", "Mail 4", "Mail 3"]);
    let mut deleted = Vec::new();
    while let Ok(published) = events.try_recv() {
        if let Event::MessageDeleted { inbox, ids } = &published.event {
            assert_eq!(inbox, &small);
            deleted.extend(ids.iter().copied());
        }
    }
    assert_eq!(deleted, ids[..2]);

    // The age cap, 7 days by default: mail from day 0 goes once day 7 has passed.
    let aged = server.mailer(Some(("aged", Mechanism::Plain)));
    let day0 = send(&aged, "app@example.test", &to, &eml("Day 0", &[]))
        .await
        .unwrap();
    clock.set(days(3));
    send(&aged, "app@example.test", &to, &eml("Day 3", &[]))
        .await
        .unwrap();
    clock.set(days(7));
    assert_eq!(ingest::retain(&server.state).await.unwrap(), 0);
    clock.set(Timestamp::from_millis(days(7).as_millis() + 1));
    assert_eq!(ingest::retain(&server.state).await.unwrap(), 1);
    let kept: Vec<_> = server
        .messages(Some("aged"))
        .await
        .into_iter()
        .map(|m| m.subject)
        .collect();
    assert_eq!(kept, ["Day 3"]);
    assert_eq!(server.state.store.raw(day0).await.unwrap(), None);
    // The inbox without an age cap still has its three, ten days on.
    clock.set(days(10));
    ingest::retain(&server.state).await.unwrap();
    assert_eq!(server.messages(Some("small")).await.len(), 3);
    assert_eq!(server.messages(Some("aged")).await.len(), 1);
}
