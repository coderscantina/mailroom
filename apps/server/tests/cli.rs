//! The client commands as a shell runs them, against a live `mailroom serve`: sendmail mode
//! from PHP and as `sendmail`, `wait`, `list`, `ingest` and `export`.

mod live;

use std::process::Command;
use std::time::Duration;

use live::{BIN, Live, run};
use mailroom_api::{MessageDetail, MessageSummary, Page};

const RESET: &str = "From: Shop <noreply@shop.test>\r\nTo: bob@example.test\r\n\
    Subject: Your sign-in code\r\n\r\nYour code is 482913.\r\n";

#[tokio::test(flavor = "multi_thread")]
async fn php_mail_lands_in_the_chosen_inbox() {
    if Command::new("php").arg("-v").output().is_err() {
        eprintln!("php is not installed, so PHP's mail() is not tested here");
        return;
    }
    let live = Live::start();
    let sendmail_path = format!("{BIN} sendmail --url {} --inbox shop -t -i", live.url);
    let script = "exit(mail('bob@example.test', 'Welcome from PHP', \"Hi Bob,\\n.\\nYour code is 482913.\", \
                  'From: Shop <noreply@shop.test>') ? 0 : 1);";
    let out = run(
        Command::new("php")
            .args(["-n", "-d", &format!("sendmail_path={sendmail_path}")])
            .args(["-r", script]),
        b"",
    );
    assert!(out.status.success(), "{out:?}");

    let page: Page<MessageSummary> = live.client.get("/api/inboxes/shop/messages").await.unwrap();
    let [message] = &page.items[..] else {
        panic!("one message in shop: {page:?}");
    };
    assert_eq!(message.subject, "Welcome from PHP");
    assert_eq!(message.to[0].address, "bob@example.test");
    // -i: the lone dot is part of the body.
    let detail: MessageDetail = live
        .client
        .get(&format!("/api/messages/{}", message.id))
        .await
        .unwrap();
    assert!(detail.text.unwrap().contains("Hi Bob,\n.\nYour code"));
    assert_eq!(detail.codes[0].value, "482913");
}

#[tokio::test(flavor = "multi_thread")]
async fn called_as_sendmail_it_takes_the_recipients_the_sender_and_the_dot() {
    let live = Live::start();
    let dir = tempfile::tempdir().unwrap();
    let sendmail = dir.path().join("sendmail");
    std::os::unix::fs::symlink(BIN, &sendmail).unwrap();
    let out = run(
        Command::new(&sendmail)
            .args(["-f", "bounce@shop.test", "--inbox", "auth", "carol@example.test"])
            .env("MAILROOM_URL", &live.url),
        b"From: Shop <noreply@shop.test>\nTo: bob@example.test\nSubject: Dot\n\nbody\n.\nnot sent\n",
    );
    assert!(out.status.success(), "{out:?}");

    let detail: MessageDetail = live
        .client
        .get("/api/messages/latest?inbox=auth")
        .await
        .unwrap();
    assert_eq!(detail.envelope.mail_from, "bounce@shop.test");
    assert_eq!(detail.envelope.rcpt_to, ["carol@example.test"]);
    let raw = live
        .client
        .send(
            hyper::Method::GET,
            &format!("/api/messages/{}/raw", detail.summary.id),
            &[],
            Vec::new(),
        )
        .await
        .unwrap();
    assert!(raw.body.ends_with(b"\n\nbody\n"), "{:?}", raw.body);
}

#[tokio::test(flavor = "multi_thread")]
async fn wait_prints_just_the_code_and_a_timeout_exits_non_zero() {
    let live = Live::start();
    let url = live.url.clone();
    let waiting = tokio::task::spawn_blocking(move || {
        run(
            Command::new(BIN)
                .args(["wait", "--inbox", "shop", "--extract", "code"])
                .env("MAILROOM_URL", url),
            b"",
        )
    });
    tokio::time::sleep(Duration::from_millis(500)).await;
    post(&live, "shop", RESET).await;
    let out = waiting.await.unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "482913\n");

    let out = live.run(&["wait", "--inbox", "shop", "--timeout", "300ms"], b"");
    assert_eq!(out.status.code(), Some(124));
    assert!(out.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("0 of 1 matching messages arrived within 300 ms"),
        "{stderr}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn list_prints_one_line_per_message_or_json() {
    let live = Live::start();
    let first = post(&live, "shop", RESET).await;
    let second = post(
        &live,
        "auth",
        &RESET.replace("sign-in code", "verification"),
    )
    .await;

    let out = live.run(&["list"], b"");
    assert!(out.status.success(), "{out:?}");
    let lines: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with(&second.id.to_string()));
    assert!(lines[0].ends_with("auth  noreply@shop.test  Your verification"));
    assert!(lines[1].ends_with("shop  noreply@shop.test  Your sign-in code"));

    let out = live.run(&["list", "--inbox", "shop", "--json"], b"");
    let page: Page<MessageSummary> = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!((page.total, page.items[0].id), (1, first.id));
}

#[tokio::test(flavor = "multi_thread")]
async fn exporting_an_inbox_and_ingesting_it_elsewhere_keeps_the_raw_bytes() {
    let live = Live::start();
    let originals: Vec<Vec<u8>> = vec![
        RESET.as_bytes().to_vec(),
        // A body line that mbox has to quote, and one that is already quoted.
        b"From: a@shop.test\r\nSubject: Quoting\r\n\r\nFrom the team\r\n>From a reply\r\n".to_vec(),
        // LF line endings, as PHP and sendmail write them.
        b"From: b@shop.test\nSubject: Plain LF\n\nline\n\n".to_vec(),
    ];
    for raw in &originals {
        post(&live, "shop", std::str::from_utf8(raw).unwrap()).await;
    }
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name).to_string_lossy().into_owned();

    // Through the server: shop as mbox, into the inbox copy.
    let out = live.run(
        &["export", "--inbox", "shop", "--mbox", &path("shop.mbox")],
        b"",
    );
    assert!(out.status.success(), "{out:?}");
    let out = live.run(&["ingest", &path("shop.mbox"), "--inbox", "copy"], b"");
    assert!(out.status.success(), "{out:?}");
    assert_eq!(raws(&live, "copy").await, originals);

    // Offline: copy as a folder, into a new data dir, and out of it again.
    let out = live.run(&["export", "--inbox", "copy", "--dir", &path("copy")], b"");
    assert!(out.status.success(), "{out:?}");
    let offline = ["--data-dir", &path("data")];
    let out = live.run(&[&["ingest", &path("copy")][..], &offline].concat(), b"");
    assert!(out.status.success(), "{out:?}");
    let out = live.run(
        &[
            &["export", "--inbox", "default", "--dir", &path("again")][..],
            &offline,
        ]
        .concat(),
        b"",
    );
    assert!(out.status.success(), "{out:?}");
    let mut files: Vec<_> = std::fs::read_dir(path("again"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();
    let again: Vec<Vec<u8>> = files
        .iter()
        .map(|file| std::fs::read(file).unwrap())
        .collect();
    assert_eq!(again, originals);
}

async fn post(live: &Live, inbox: &str, raw: &str) -> MessageSummary {
    live.client
        .post_message(
            &format!("/api/messages?inbox={inbox}"),
            raw.as_bytes().to_vec(),
        )
        .await
        .unwrap()
}

/// The raw bytes of every message in `inbox`, oldest first.
async fn raws(live: &Live, inbox: &str) -> Vec<Vec<u8>> {
    let page: Page<MessageSummary> = live
        .client
        .get(&format!("/api/inboxes/{inbox}/messages"))
        .await
        .unwrap();
    let mut raws = Vec::new();
    for message in page.items.iter().rev() {
        let reply = live
            .client
            .send(
                hyper::Method::GET,
                &format!("/api/messages/{}/raw", message.id),
                &[],
                Vec::new(),
            )
            .await
            .unwrap();
        raws.push(reply.body.to_vec());
    }
    raws
}
