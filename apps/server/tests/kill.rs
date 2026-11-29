//! Kills the real binary in the middle of ingest and checks that every message it answered
//! 250 for is in the data dir afterwards. Also the one place that starts `mailroom serve`
//! as a process, so it covers the settings order: environment over `config.toml`.

mod common;

use std::io::{BufRead as _, BufReader};
use std::net::SocketAddr;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::{eml, mailer, send};
use jiff::tz::TimeZone;
use lettre::transport::smtp::authentication::Mechanism;
use mailroom_api::Id;
use mailroom_store::{Search, Store, StoreOptions};

const SENDERS: usize = 8;
/// Acknowledged messages to wait for before the kill. Each sender has its own inbox, so no
/// inbox comes near its cap of 1,000 and retention deletes nothing.
const KILL_AFTER: usize = 400;

#[tokio::test(flavor = "multi_thread")]
async fn killing_the_server_during_ingest_loses_no_acknowledged_message() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().join("data");
    let config = dir.path().join("config.toml");
    // Port 1 cannot be bound without root: the server only starts if the environment wins.
    std::fs::write(
        &config,
        format!("data_dir = {data_dir:?}\nsmtp_bind = \"127.0.0.1:1\"\ndisk_reserve = 0\n"),
    )
    .unwrap();
    let mut server = Command::new(env!("CARGO_BIN_EXE_mailroom"))
        .args(["serve", "--config"])
        .arg(&config)
        .env("MAILROOM_SMTP_BIND", "127.0.0.1:0")
        .env("MAILROOM_HTTP_BIND", "127.0.0.1:0")
        .env("MAILROOM_LOG", "info")
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut log = BufReader::new(server.stderr.take().unwrap())
        .lines()
        .map_while(Result::ok);
    let smtp: SocketAddr = log
        .find_map(|line| {
            line.split_once("SMTP listening on ")
                .map(|(_, addr)| addr.trim().to_owned())
        })
        .expect("the server logs its SMTP address")
        .parse()
        .unwrap();
    // Keeps reading, so the server never writes its log into a closed pipe.
    std::thread::spawn(move || log.for_each(drop));

    let acknowledged: Arc<Mutex<Vec<Id>>> = Arc::default();
    let senders: Vec<_> = (0..SENDERS)
        .map(|sender| {
            let acknowledged = Arc::clone(&acknowledged);
            tokio::spawn(async move {
                let inbox = format!("kill-{sender}");
                let mailer = mailer(smtp, Some((&inbox, Mechanism::Plain)));
                let mut failures = 0;
                for n in 0.. {
                    let raw = eml(&format!("Kill {sender}-{n}"), &[]);
                    match send(&mailer, "app@example.test", &["user@example.test"], &raw).await {
                        Ok(id) => acknowledged.lock().unwrap().push(id),
                        // The server is gone.
                        Err(_) => {
                            failures += 1;
                            break;
                        }
                    }
                }
                failures
            })
        })
        .collect();

    let deadline = Instant::now() + Duration::from_secs(60);
    while acknowledged.lock().unwrap().len() < KILL_AFTER {
        assert!(Instant::now() < deadline, "the senders stalled");
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    server.kill().unwrap();
    server.wait().unwrap();
    let mut interrupted = 0;
    for sender in senders {
        interrupted += sender.await.unwrap();
    }
    assert_eq!(interrupted, SENDERS, "every sender was cut off by the kill");

    // The store replays the write-ahead log the killed server left behind.
    let options = StoreOptions {
        disk_reserve_bytes: 0,
        ..StoreOptions::default()
    };
    let store = Store::open(&data_dir, options).await.unwrap();
    let search = Search {
        q: String::new(),
        tz: TimeZone::UTC,
        now: jiff::Timestamp::now().into(),
    };
    let mut stored = Vec::new();
    let mut before = None;
    loop {
        let page = store.messages(None, &search, before, 500).await.unwrap();
        stored.extend(page.items.iter().map(|item| item.id));
        before = page.next_cursor;
        if before.is_none() {
            break;
        }
    }
    let acknowledged = acknowledged.lock().unwrap().clone();
    assert!(acknowledged.len() >= KILL_AFTER);
    let lost: Vec<_> = acknowledged
        .iter()
        .filter(|id| !stored.contains(id))
        .collect();
    assert!(
        lost.is_empty(),
        "{} of {} acknowledged messages are gone",
        lost.len(),
        acknowledged.len()
    );
    // A stored message is whole: summary and raw bytes.
    let last = *acknowledged.last().unwrap();
    assert!(
        store
            .raw(last)
            .await
            .unwrap()
            .is_some_and(|raw| raw.starts_with(b"From: App"))
    );
    let total: u32 = store
        .inboxes()
        .await
        .unwrap()
        .iter()
        .map(|inbox| inbox.total)
        .sum();
    assert_eq!(total as usize, stored.len());
    println!(
        "acknowledged {} messages before the kill, {} are stored",
        acknowledged.len(),
        stored.len()
    );
}
