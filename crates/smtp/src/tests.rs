//! Sessions over an in-memory stream. The server tests in `apps/server` repeat the main
//! paths over TCP with a real client.

use std::sync::Mutex;

use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, ServerName};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, DuplexStream};
use tokio_rustls::TlsConnector;

use super::*;

/// Keeps what it is given, or turns everything away. `chaos` belongs to the inbox `flaky`.
#[derive(Default)]
struct Inbox {
    delivered: Mutex<Vec<Delivery>>,
    reject: Option<Rejection>,
    chaos: Chaos,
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

    fn chaos(&self, inbox: Option<&str>) -> Chaos {
        match inbox {
            Some("flaky") => self.chaos,
            _ => Chaos::default(),
        }
    }
}

/// A client that waits for each reply, for exchanges that depend on one.
struct Client<S>(BufReader<S>);

impl<S: AsyncRead + AsyncWrite + Unpin> Client<S> {
    /// The lines of the next reply.
    async fn lines(&mut self) -> Vec<String> {
        let mut lines = Vec::new();
        loop {
            let mut line = String::new();
            assert!(self.0.read_line(&mut line).await.unwrap() > 0, "closed");
            let last = line.as_bytes()[3] == b' ';
            lines.push(line.trim_end().to_owned());
            if last {
                return lines;
            }
        }
    }

    /// Sends one line and returns the last line of the reply.
    async fn send(&mut self, line: &str) -> String {
        let wire = format!("{line}\r\n");
        self.0.get_mut().write_all(wire.as_bytes()).await.unwrap();
        self.lines().await.pop().unwrap()
    }

    /// Sends EHLO and returns what the server offers.
    async fn ehlo(&mut self) -> Vec<String> {
        let wire = b"EHLO app.test\r\n";
        self.0.get_mut().write_all(wire).await.unwrap();
        let lines = self.lines().await;
        lines
            .iter()
            .skip(1)
            .map(|line| line[4..].to_owned())
            .collect()
    }

    /// Answers a CRAM-MD5 challenge for `username` with `password`.
    async fn cram_md5(&mut self, username: &str, password: &str) -> String {
        let challenge = self.send("AUTH CRAM-MD5").await;
        let challenge = decode(challenge.strip_prefix("334 ").unwrap()).unwrap();
        let digest = auth::tests::cram_digest(password, &challenge);
        self.send(&BASE64.encode(format!("{username} {digest}")))
            .await
    }
}

/// An acceptor with a fresh self-signed certificate and a connector that trusts it.
fn tls() -> (TlsAcceptor, TlsConnector) {
    let made = self_signed(&["localhost"]).unwrap();
    let acceptor = acceptor(made.cert_pem.as_bytes(), made.key_pem.as_bytes()).unwrap();
    let mut roots = rustls::RootCertStore::empty();
    roots
        .add(CertificateDer::from_pem_slice(made.cert_pem.as_bytes()).unwrap())
        .unwrap();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let client = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    (acceptor, TlsConnector::from(Arc::new(client)))
}

fn localhost() -> ServerName<'static> {
    ServerName::try_from("localhost").unwrap()
}

/// An auth file with a bcrypt entry that names another inbox and an entry for CRAM-MD5.
fn auth_file() -> Option<Arc<AuthFile>> {
    let hash = bcrypt::hash("s3cret", 4).unwrap();
    let text = format!("shop:{hash}:storefront\nci:{{PLAIN}}pipeline\n");
    Some(Arc::new(AuthFile::parse(&text).unwrap()))
}

/// `\0username\0password` as AUTH PLAIN sends it.
fn plain(username: &str, password: &str) -> String {
    BASE64.encode(format!("\0{username}\0{password}"))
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
            "250 AUTH PLAIN LOGIN CRAM-MD5",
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
            inbox: None,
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
async fn without_an_auth_file_every_mechanism_accepts_any_credentials() {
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
        &["AUTH XOAUTH2\r\nAUTH PLAIN !!!\r\nAUTH PLAIN AHNob3AAc2VjcmV0\r\nAUTH PLAIN AHNob3AAc2VjcmV0\r\n"],
    )
    .await;
    assert_eq!(codes(&replies), ["220", "504", "501", "235", "503"]);

    let (client, server) = tokio::io::duplex(4096);
    let config = Config::default();
    let client_side = async {
        let mut client = Client(BufReader::new(client));
        client.lines().await;
        assert!(
            client
                .cram_md5("Shop Frontend", "anything")
                .await
                .starts_with("235")
        );
        client.send(message.trim_end()).await
    };
    let (served, reply) = tokio::join!(serve(server, &config, &inbox), client_side);
    served.unwrap();
    assert!(reply.starts_with("250"), "{reply}");
    let delivered = inbox.delivered.lock().unwrap();
    let last = delivered.last().unwrap();
    assert_eq!(last.username.as_deref(), Some("Shop Frontend"));
    assert_eq!(last.inbox.as_deref(), Some("Shop Frontend"));
}

#[tokio::test]
async fn an_auth_file_refuses_mail_without_a_matching_login() {
    let inbox = Inbox::default();
    let config = Config {
        auth: auth_file(),
        auth_allow_insecure: true,
        ..Config::default()
    };
    let (client, server) = tokio::io::duplex(4096);
    let client_side = async {
        let mut client = Client(BufReader::new(client));
        client.lines().await;
        assert_eq!(
            client.ehlo().await.last().unwrap(),
            "AUTH PLAIN LOGIN CRAM-MD5"
        );
        let mut replies = vec![client.send("MAIL FROM:<a@x.test>").await];
        // A wrong password, an unknown user and a hashed entry asked for CRAM-MD5.
        replies.push(
            client
                .send(&format!("AUTH PLAIN {}", plain("shop", "wrong")))
                .await,
        );
        replies.push(
            client
                .send(&format!("AUTH PLAIN {}", plain("nobody", "s3cret")))
                .await,
        );
        client.send("AUTH LOGIN").await;
        client.send(&BASE64.encode("shop")).await;
        replies.push(client.send(&BASE64.encode("wrong")).await);
        replies.push(client.cram_md5("ci", "wrong").await);
        replies.push(client.cram_md5("shop", "s3cret").await);
        replies.push(client.send("MAIL FROM:<a@x.test>").await);
        // The right ones, each in a transaction of its own session state.
        replies.push(
            client
                .send(&format!("AUTH PLAIN {}", plain("shop", "s3cret")))
                .await,
        );
        replies.push(client.send("MAIL FROM:<a@x.test>").await);
        replies
    };
    let (served, replies) = tokio::join!(serve(server, &config, &inbox), client_side);
    served.unwrap();
    assert_eq!(
        codes(&replies),
        [
            "530", "535", "535", "535", "535", "535", "530", "235", "250"
        ]
    );

    // LOGIN and CRAM-MD5 pass with the right password, and the entry names the inbox.
    for mechanism in [Mechanism::Login, Mechanism::CramMd5] {
        let (client, server) = tokio::io::duplex(4096);
        let client_side = async {
            let mut client = Client(BufReader::new(client));
            client.lines().await;
            let authenticated = match mechanism {
                Mechanism::CramMd5 => client.cram_md5("ci", "pipeline").await,
                _ => {
                    client.send("AUTH LOGIN").await;
                    client.send(&BASE64.encode("shop")).await;
                    client.send(&BASE64.encode("s3cret")).await
                }
            };
            assert!(authenticated.starts_with("235"), "{authenticated}");
            client.send("MAIL FROM:<a@x.test>").await;
            client.send("RCPT TO:<b@x.test>").await;
            client.send("DATA").await;
            client.send("x\r\n.").await
        };
        let (served, reply) = tokio::join!(serve(server, &config, &inbox), client_side);
        served.unwrap();
        assert!(reply.starts_with("250"), "{reply}");
    }
    let delivered = inbox.delivered.lock().unwrap();
    let routes: Vec<_> = delivered
        .iter()
        .map(|d| (d.username.as_deref(), d.inbox.as_deref()))
        .collect();
    assert_eq!(
        routes,
        [(Some("shop"), Some("storefront")), (Some("ci"), Some("ci"))]
    );
}

#[tokio::test]
async fn auth_file_passwords_wait_for_starttls_and_nothing_crosses_the_handshake() {
    let inbox = Inbox::default();
    let (acceptor, connector) = tls();
    let config = Config {
        auth: auth_file(),
        tls: Tls::StartTls(acceptor),
        ..Config::default()
    };
    let (client, server) = tokio::io::duplex(16 * 1024);
    let client_side = async {
        let mut client = Client(BufReader::new(client));
        client.lines().await;
        // In plain text only CRAM-MD5 is offered: it never sends the password.
        let offered = client.ehlo().await;
        assert_eq!(offered[offered.len() - 2..], ["STARTTLS", "AUTH CRAM-MD5"]);
        let refused = client
            .send(&format!("AUTH PLAIN {}", plain("shop", "s3cret")))
            .await;
        assert!(refused.starts_with("538 "), "{refused}");
        // A command sent in the same packet as STARTTLS must not run inside TLS.
        let ready = client.send("STARTTLS\r\nRSET").await;
        assert!(ready.starts_with("220 "), "{ready}");
        let stream = connector
            .connect(localhost(), client.0.into_inner())
            .await
            .unwrap();
        let mut client = Client(BufReader::new(stream));
        let offered = client.ehlo().await;
        assert_eq!(offered.last().unwrap(), "AUTH PLAIN LOGIN CRAM-MD5");
        assert!(!offered.contains(&"STARTTLS".to_owned()));
        let again = client.send("STARTTLS").await;
        assert!(again.starts_with("503 "), "{again}");
        client
            .send(&format!("AUTH PLAIN {}", plain("shop", "s3cret")))
            .await
    };
    let (served, authenticated) = tokio::join!(serve(server, &config, &inbox), client_side);
    served.unwrap();
    assert!(authenticated.starts_with("235 "), "{authenticated}");
}

#[tokio::test]
async fn implicit_tls_starts_with_the_handshake() {
    let inbox = Inbox::default();
    let (acceptor, connector) = tls();
    let config = Config {
        auth: auth_file(),
        tls: Tls::Implicit(acceptor),
        ..Config::default()
    };
    let (client, server) = tokio::io::duplex(16 * 1024);
    let client_side = async {
        let stream = connector.connect(localhost(), client).await.unwrap();
        let mut client = Client(BufReader::new(stream));
        assert!(client.lines().await[0].starts_with("220 "));
        let offered = client.ehlo().await;
        assert_eq!(offered.last().unwrap(), "AUTH PLAIN LOGIN CRAM-MD5");
        assert!(!offered.contains(&"STARTTLS".to_owned()));
        client.send("QUIT").await
    };
    let (served, bye) = tokio::join!(serve(server, &config, &inbox), client_side);
    served.unwrap();
    assert!(bye.starts_with("221 "), "{bye}");
}

#[tokio::test]
async fn chaos_fails_the_command_of_its_trigger_for_its_inbox_only() {
    let always = |code| {
        Some(Trigger {
            code,
            probability: 100,
        })
    };
    let never = Some(Trigger {
        code: 550,
        probability: 0,
    });
    let mail = "MAIL FROM:<a@x.test>\r\nRCPT TO:<b@x.test>\r\nRCPT TO:<c@x.test>\r\nDATA\r\n";
    let login = |username: &str| format!("AUTH PLAIN {}\r\n", plain(username, "any"));
    let cases = [
        (
            Chaos {
                mail_from: always(421),
                ..Chaos::default()
            },
            ["220", "235", "421", "503", "503", "503"],
        ),
        (
            Chaos {
                rcpt_to: always(451),
                ..Chaos::default()
            },
            ["220", "235", "250", "451", "451", "503"],
        ),
        (
            Chaos {
                auth: always(535),
                ..Chaos::default()
            },
            ["220", "535", "250", "250", "250", "354"],
        ),
        (
            Chaos {
                mail_from: never,
                rcpt_to: never,
                auth: never,
            },
            ["220", "235", "250", "250", "250", "354"],
        ),
    ];
    for (chaos, expected) in cases {
        let inbox = Inbox {
            chaos,
            ..Inbox::default()
        };
        let replies = session(Config::default(), &inbox, &[&login("flaky"), mail]).await;
        assert_eq!(codes(&replies), expected, "{chaos:?}");
        // Another inbox on the same server is not touched.
        let replies = session(Config::default(), &inbox, &[&login("calm"), mail]).await;
        assert_eq!(codes(&replies), ["220", "235", "250", "250", "250", "354"]);
    }
    let inbox = Inbox {
        chaos: Chaos {
            rcpt_to: always(451),
            ..Chaos::default()
        },
        ..Inbox::default()
    };
    let replies = session(Config::default(), &inbox, &[&login("flaky"), mail]).await;
    assert_eq!(
        replies[3],
        "451 4.0.0 Chaos: this inbox fails this command on purpose"
    );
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

#[tokio::test]
async fn an_http_request_ends_the_session_before_its_body_runs() {
    let inbox = Inbox::default();
    // What a web page's form post to the SMTP port looks like: SMTP commands as the body.
    let request = "POST / HTTP/1.1\r\nHost: 127.0.0.1:1025\r\nContent-Type: text/plain\r\n\r\n\
        EHLO page\r\nMAIL FROM:<a@x.test>\r\nRCPT TO:<b@x.test>\r\nDATA\r\nSubject: x\r\n\r\nhi\r\n.\r\n";
    let replies = session(Config::default(), &inbox, &[request]).await;
    assert_eq!(codes(&replies), ["220", "554"]);
    assert!(inbox.delivered.lock().unwrap().is_empty());

    let preflight = "OPTIONS / HTTP/1.1\r\nHost: 127.0.0.1:1025\r\n\r\n";
    let replies = session(Config::default(), &inbox, &[preflight, "NOOP\r\n"]).await;
    assert_eq!(codes(&replies), ["220", "554"]);
}

#[tokio::test]
async fn too_many_wrong_logins_close_the_connection() {
    let inbox = Inbox::default();
    let config = Config {
        auth: auth_file(),
        auth_allow_insecure: true,
        ..Config::default()
    };
    let wrong = format!("AUTH PLAIN {}\r\n", plain("shop", "wrong"));
    let right = format!("AUTH PLAIN {}\r\n", plain("shop", "s3cret"));
    let mut lines = vec![wrong.as_str(); MAX_FAILED_LOGINS as usize];
    // Never reached: the connection is closed by then.
    lines.push(&right);
    let replies = session(config, &inbox, &lines).await;
    let mut expected = vec!["220"];
    expected.extend(vec!["535"; MAX_FAILED_LOGINS as usize - 1]);
    expected.push("421");
    assert_eq!(codes(&replies), expected);
}

#[tokio::test]
async fn a_command_line_over_the_limit_ends_the_session() {
    let inbox = Inbox::default();
    // Both arrive whole in one read, line break included.
    let fits = format!("NOOP {}\r\n", "x".repeat(4090));
    let replies = session(Config::default(), &inbox, &[&fits, "NOOP\r\n"]).await;
    assert_eq!(codes(&replies), ["220", "250", "250"]);
    let long = format!("NOOP {}\r\nNOOP\r\n", "x".repeat(4092));
    let replies = session(Config::default(), &inbox, &[&long]).await;
    assert_eq!(codes(&replies), ["220", "500"]);
    assert_eq!(replies[1], "500 5.5.2 Line too long");
}
