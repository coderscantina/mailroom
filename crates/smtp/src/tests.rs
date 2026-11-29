//! Sessions over an in-memory stream. The server tests in `apps/server` repeat the main
//! paths over TCP with a real client.

use std::sync::Mutex;

use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};

use super::*;

/// Keeps what it is given, or turns everything away.
#[derive(Default)]
struct Inbox {
    delivered: Mutex<Vec<Delivery>>,
    reject: Option<Rejection>,
}

impl Handler for Inbox {
    async fn deliver(&self, delivery: Delivery) -> Result<String, Rejection> {
        if let Some(rejection) = self.reject {
            return Err(rejection);
        }
        let mut delivered = self.delivered.lock().unwrap();
        delivered.push(delivery);
        Ok(format!("MSG{}", delivered.len()))
    }
}

/// Sends `input` in the given chunks, closes the sending side and returns every reply line.
async fn session(config: Config, inbox: &Inbox, chunks: &[&str]) -> Vec<String> {
    let (mut client, server) = tokio::io::duplex(64 * 1024);
    let client_side = async {
        for chunk in chunks {
            client.write_all(chunk.as_bytes()).await.unwrap();
            // Lets the server see this chunk on its own.
            tokio::task::yield_now().await;
        }
        read_to_end(client).await
    };
    let (served, replies) = tokio::join!(serve(server, &config, inbox), client_side);
    served.unwrap();
    replies
}

async fn read_to_end(mut client: DuplexStream) -> Vec<String> {
    client.shutdown().await.unwrap();
    let mut replies = String::new();
    client.read_to_string(&mut replies).await.unwrap();
    replies.lines().map(str::to_owned).collect()
}

fn codes(replies: &[String]) -> Vec<&str> {
    replies.iter().map(|line| &line[..3]).collect()
}

#[tokio::test]
async fn a_pipelined_session_delivers_the_message_as_sent() {
    let inbox = Inbox::default();
    let replies = session(
        Config::default(),
        &inbox,
        &["EHLO app.test\r\nMAIL FROM:<a@app.test> SIZE=40 BODY=8BITMIME\r\nRCPT TO:<b@x.test>\r\n\
           rcpt to: c@x.test\r\nDATA\r\nSubject: Hi\r\n\r\n..dot\r\nGr\u{fc}\u{df}e\r\n.\r\nQUIT\r\n"],
    )
    .await;
    assert_eq!(
        replies,
        [
            "220 mailroom ESMTP Mailroom",
            "250-mailroom",
            "250-SIZE 26214400",
            "250-8BITMIME",
            "250-SMTPUTF8",
            "250-PIPELINING",
            "250-ENHANCEDSTATUSCODES",
            "250 AUTH PLAIN LOGIN",
            "250 2.1.0 Ok",
            "250 2.1.5 Ok",
            "250 2.1.5 Ok",
            "354 End data with <CR><LF>.<CR><LF>",
            "250 2.0.0 Ok: queued as MSG1",
            "221 2.0.0 Bye",
        ]
    );
    let delivered = inbox.delivered.lock().unwrap();
    assert_eq!(
        delivered[..],
        [Delivery {
            mail_from: "a@app.test".to_owned(),
            rcpt_to: vec!["b@x.test".to_owned(), "c@x.test".to_owned()],
            username: None,
            helo: Some("app.test".to_owned()),
            data: "Subject: Hi\r\n\r\n.dot\r\nGr\u{fc}\u{df}e\r\n"
                .as_bytes()
                .to_vec(),
        }]
    );
}

#[tokio::test]
async fn the_end_marker_is_found_across_reads() {
    let inbox = Inbox::default();
    let replies = session(
        Config::default(),
        &inbox,
        &[
            "HELO app\r\nMAIL FROM:<>\r\nRCPT TO:<b@x.test>\r\nDATA\r\n",
            "one\r",
            "\n.",
            "\r",
            "\nMAIL FROM:<a@x.test>\r\nRCPT TO:<b@x.test>\r\nDATA\r\n.\r\n",
        ],
    )
    .await;
    assert_eq!(
        codes(&replies),
        [
            "220", "250", "250", "250", "354", "250", "250", "250", "354", "250"
        ]
    );
    let delivered = inbox.delivered.lock().unwrap();
    assert_eq!(
        (delivered[0].mail_from.as_str(), &delivered[0].data[..]),
        ("", &b"one\r\n"[..])
    );
    assert_eq!(
        (delivered[1].mail_from.as_str(), &delivered[1].data[..]),
        ("a@x.test", &b""[..])
    );
}

#[tokio::test]
async fn auth_plain_and_login_accept_any_credentials() {
    let inbox = Inbox::default();
    let message = "MAIL FROM:<a@x.test>\r\nRCPT TO:<b@x.test>\r\nDATA\r\nx\r\n.\r\n";
    // "\0shop\0secret", then "shop" and "secret" answered to the two LOGIN prompts.
    for auth in [
        "AUTH PLAIN AHNob3AAc2VjcmV0\r\n",
        "AUTH PLAIN\r\nAHNob3AAc2VjcmV0\r\n",
        "AUTH LOGIN\r\nc2hvcA==\r\nc2VjcmV0\r\n",
        "AUTH LOGIN c2hvcA==\r\nc2VjcmV0\r\n",
    ] {
        let replies = session(Config::default(), &inbox, &["EHLO app\r\n", auth, message]).await;
        assert_eq!(
            replies
                .iter()
                .filter(|line| line.starts_with("235"))
                .count(),
            1,
            "{auth}"
        );
    }
    let usernames: Vec<_> = inbox
        .delivered
        .lock()
        .unwrap()
        .iter()
        .map(|delivery| delivery.username.clone())
        .collect();
    assert_eq!(
        usernames,
        [
            Some("shop".to_owned()),
            Some("shop".to_owned()),
            Some("shop".to_owned()),
            Some("shop".to_owned())
        ]
    );

    let replies = session(
        Config::default(),
        &inbox,
        &["AUTH CRAM-MD5\r\nAUTH PLAIN !!!\r\nAUTH PLAIN AHNob3AAc2VjcmV0\r\nAUTH PLAIN AHNob3AAc2VjcmV0\r\n"],
    )
    .await;
    assert_eq!(codes(&replies), ["220", "504", "501", "235", "503"]);
}

#[tokio::test]
async fn limits_and_command_order_are_enforced() {
    let inbox = Inbox::default();
    let config = Config {
        max_message_size: 20,
        max_recipients: 2,
        ..Config::default()
    };
    let replies = session(
        config,
        &inbox,
        &[
            // Out of order, bad syntax and an unknown command.
            "RCPT TO:<b@x.test>\r\nDATA\r\nMAIL TO:<a@x.test>\r\nBDAT 5\r\n",
            // An announced size over the limit.
            "MAIL FROM:<a@x.test> SIZE=21\r\n",
            // A third recipient.
            "MAIL FROM:<a@x.test>\r\nMAIL FROM:<a@x.test>\r\nRCPT TO:<1@x.test>\r\nRCPT TO:<2@x.test>\r\nRCPT TO:<3@x.test>\r\n",
            // 21 bytes of data, then a message that fits.
            "DATA\r\n1234567890123456789\r\n.\r\n",
            "MAIL FROM:<a@x.test>\r\nRCPT TO:<1@x.test>\r\nDATA\r\n",
            "123456789012345678\r\n.\r\nNOOP\r\n",
        ],
    )
    .await;
    assert_eq!(
        codes(&replies),
        [
            "220", "503", "503", "501", "500", "552", "250", "503", "250", "250", "452", "354",
            "552", "250", "250", "354", "250", "250"
        ]
    );
    let delivered = inbox.delivered.lock().unwrap();
    assert_eq!(delivered.len(), 1);
    assert_eq!(delivered[0].data.len(), 20);
}

#[tokio::test]
async fn an_oversized_message_is_read_to_its_end_and_dropped() {
    let inbox = Inbox::default();
    let config = Config {
        max_message_size: 1000,
        ..Config::default()
    };
    let big = format!("{}\r\n", "x".repeat(70)).repeat(200);
    let replies = session(
        config,
        &inbox,
        &[
            "MAIL FROM:<a@x.test>\r\nRCPT TO:<b@x.test>\r\nDATA\r\n",
            &big[..5000],
            &big[5000..],
            ".\r\nNOOP\r\n",
        ],
    )
    .await;
    assert_eq!(codes(&replies), ["220", "250", "250", "354", "552", "250"]);
    assert!(inbox.delivered.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_rejected_message_gets_a_temporary_failure() {
    let message = "MAIL FROM:<a@x.test>\r\nRCPT TO:<b@x.test>\r\nDATA\r\nx\r\n.\r\n";
    for (rejection, code) in [
        (Rejection::InsufficientStorage, "452"),
        (Rejection::Busy, "452"),
        (Rejection::Failed, "451"),
    ] {
        let inbox = Inbox {
            reject: Some(rejection),
            ..Inbox::default()
        };
        let replies = session(Config::default(), &inbox, &[message]).await;
        assert_eq!(codes(&replies).last(), Some(&code));
    }
}

#[tokio::test(start_paused = true)]
async fn an_idle_client_is_disconnected() {
    let inbox = Inbox::default();
    let (mut client, server) = tokio::io::duplex(1024);
    let config = Config::default();
    let served = serve(server, &config, &inbox);
    let waiting = async {
        let mut replies = String::new();
        client.read_to_string(&mut replies).await.unwrap();
        replies
    };
    let (served, replies) = tokio::join!(served, waiting);
    served.unwrap();
    assert!(replies.ends_with("421 4.4.2 Idle for too long, closing\r\n"));
}
