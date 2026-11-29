//! SMTP sessions over real TCP: lettre and a raw socket client against the auth file,
//! STARTTLS and implicit TLS, chaos set through the API, and what lettre does not send,
//! such as CRAM-MD5, long lines and pipelined DATA.

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use common::{Mailer, Server, eml, send};
use hmac::{Hmac, KeyInit as _, Mac as _};
use http_body_util::BodyExt as _;
use lettre::transport::smtp::authentication::{Credentials, Mechanism};
use lettre::transport::smtp::client::{Certificate, Tls, TlsParameters};
use mailroom_server::clock::Clock;
use mailroom_server::http::{Access, Ctx, WebSource, router};
use mailroom_server::hub::Event;
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, ServerName};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncRead, AsyncWrite, AsyncWriteExt as _, BufReader};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tower::ServiceExt as _;

/// A raw SMTP client that waits for each reply.
struct Client<S>(BufReader<S>);

impl<S: AsyncRead + Unpin> Client<S> {
    /// The next reply, skipping the `250-` lines of a multi-line one.
    async fn reply(&mut self) -> String {
        loop {
            let mut line = String::new();
            let read = self.0.read_line(&mut line).await.unwrap();
            assert!(read > 0, "the server closed the connection");
            if line.as_bytes().get(3) != Some(&b'-') {
                return line.trim_end().to_owned();
            }
        }
    }
}

impl<S: AsyncRead + AsyncWrite + Unpin> Client<S> {
    async fn write(&mut self, wire: &str) {
        self.0.get_mut().write_all(wire.as_bytes()).await.unwrap();
    }

    /// Sends one line and returns the reply.
    async fn send(&mut self, line: &str) -> String {
        self.write(&format!("{line}\r\n")).await;
        self.reply().await
    }

    /// Answers the CRAM-MD5 challenge as RFC 2195 says and returns the verdict.
    async fn cram_md5(&mut self, username: &str, password: &str) -> String {
        let challenge = self.send("AUTH CRAM-MD5").await;
        let challenge = BASE64.decode(challenge.strip_prefix("334 ").unwrap());
        let mut mac = Hmac::<md5::Md5>::new_from_slice(password.as_bytes()).unwrap();
        mac.update(&challenge.unwrap());
        let digest: String = mac
            .finalize()
            .into_bytes()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        self.send(&BASE64.encode(format!("{username} {digest}")))
            .await
    }
}

/// A plain-text client that has read the greeting.
async fn connect(server: &Server) -> Client<TcpStream> {
    let mut client = Client(BufReader::new(
        TcpStream::connect(server.smtp).await.unwrap(),
    ));
    assert!(client.reply().await.starts_with("220 "));
    client
}

/// The self-signed certificate the server made in its data dir.
fn certificate(server: &Server) -> Vec<u8> {
    std::fs::read(server.state.store.data_dir().join("tls/smtp-cert.pem")).unwrap()
}

/// A TLS connector that trusts only `cert_pem`.
fn connector(cert_pem: &[u8]) -> TlsConnector {
    let mut roots = rustls::RootCertStore::empty();
    roots
        .add(CertificateDer::from_pem_slice(cert_pem).unwrap())
        .unwrap();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    TlsConnector::from(Arc::new(config))
}

fn localhost() -> ServerName<'static> {
    ServerName::try_from("localhost").unwrap()
}

/// How a client reaches a listener.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Wire {
    StartTls,
    Implicit,
}

impl Wire {
    fn flag(self) -> &'static str {
        match self {
            Self::StartTls => "starttls",
            Self::Implicit => "implicit",
        }
    }
}

/// A lettre client that trusts `cert_pem` and logs in with `mechanism`.
fn tls_mailer(
    server: &Server,
    wire: Wire,
    cert_pem: &[u8],
    login: (&str, &str, Mechanism),
) -> Mailer {
    let parameters = TlsParameters::builder("localhost".to_owned())
        .add_root_certificate(Certificate::from_pem(cert_pem).unwrap())
        .build_rustls()
        .unwrap();
    let (username, password, mechanism) = login;
    Mailer::builder_dangerous("127.0.0.1")
        .port(server.smtp.port())
        .tls(match wire {
            Wire::StartTls => Tls::Required(parameters),
            Wire::Implicit => Tls::Wrapper(parameters),
        })
        .credentials(Credentials::new(username.to_owned(), password.to_owned()))
        .authentication(vec![mechanism])
        .build()
}

/// A raw client inside TLS: after STARTTLS, or from the first byte.
async fn tls_client(
    server: &Server,
    wire: Wire,
    cert_pem: &[u8],
) -> Client<tokio_rustls::client::TlsStream<TcpStream>> {
    let stream = match wire {
        Wire::StartTls => {
            let mut client = connect(server).await;
            assert!(client.send("STARTTLS").await.starts_with("220 "));
            client.0.into_inner()
        }
        Wire::Implicit => TcpStream::connect(server.smtp).await.unwrap(),
    };
    let stream = connector(cert_pem)
        .connect(localhost(), stream)
        .await
        .unwrap();
    let mut client = Client(BufReader::new(stream));
    if wire == Wire::Implicit {
        assert!(client.reply().await.starts_with("220 "));
    }
    client
}

/// An auth file: `shop` with a bcrypt hash and its mail in `storefront`, `ci` with a plain
/// password for CRAM-MD5.
fn auth_file(dir: &Path) -> PathBuf {
    let path = dir.join("smtp-users");
    let hash = bcrypt::hash("s3cret", 4).unwrap();
    std::fs::write(
        &path,
        format!("shop:{hash}:storefront\nci:{{PLAIN}}pipeline\n"),
    )
    .unwrap();
    path
}

/// Calls the API of a server's state and returns the status and the JSON body.
async fn api(
    server: &Server,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let ctx = Ctx {
        state: Arc::clone(&server.state),
        access: Access::default(),
        http_addr: "127.0.0.1:8025".parse().unwrap(),
        web: WebSource::Dir(server.state.store.data_dir().to_owned()),
    };
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, "localhost:8025")
        .header(header::CONTENT_TYPE, "application/json");
    let body = body.map_or_else(Body::empty, |json| Body::from(json.to_string()));
    let response = router(ctx)
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

const TO: [&str; 1] = ["user@example.test"];

#[tokio::test]
async fn each_auth_method_passes_over_starttls_and_implicit_tls_and_bad_credentials_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let users = auth_file(dir.path());
    for wire in [Wire::StartTls, Wire::Implicit] {
        let flags = [
            "--smtp-auth-file",
            users.to_str().unwrap(),
            "--smtp-tls",
            wire.flag(),
        ];
        let server = Server::start(Clock::system(), &flags).await;
        let cert = certificate(&server);

        // PLAIN and LOGIN with lettre.
        for mechanism in [Mechanism::Plain, Mechanism::Login] {
            let subject = format!("{mechanism:?} over {wire:?}");
            let mailer = tls_mailer(&server, wire, &cert, ("shop", "s3cret", mechanism));
            let id = send(&mailer, "app@example.test", &TO, &eml(&subject, &[]))
                .await
                .unwrap();
            assert_eq!(
                server.messages(Some("storefront")).await[0].id,
                id,
                "{subject}"
            );
            let wrong = tls_mailer(&server, wire, &cert, ("shop", "guess", mechanism));
            let error = send(&wrong, "app@example.test", &TO, &eml("Never", &[]))
                .await
                .unwrap_err();
            assert!(
                error.contains("535") || error.contains("5.7.8"),
                "{subject}: {error}"
            );
        }

        // CRAM-MD5, which lettre does not speak, with a raw client inside TLS.
        let mut client = tls_client(&server, wire, &cert).await;
        client.send("EHLO app.test").await;
        assert!(client.cram_md5("ci", "guess").await.starts_with("535 "));
        assert!(client.cram_md5("ci", "pipeline").await.starts_with("235 "));
        client.send("MAIL FROM:<app@example.test>").await;
        client.send("RCPT TO:<user@example.test>").await;
        client.send("DATA").await;
        let stored = client.send("Subject: Cram\r\n\r\nHello\r\n.").await;
        assert!(stored.starts_with("250 "), "{stored}");
        assert_eq!(server.messages(Some("ci")).await[0].subject, "Cram");

        // Nothing got in without a login, and nothing arrived for the refused ones.
        let mut client = tls_client(&server, wire, &cert).await;
        client.send("EHLO app.test").await;
        let refused = client.send("MAIL FROM:<app@example.test>").await;
        assert!(refused.starts_with("530 "), "{refused}");
        assert_eq!(server.messages(None).await.len(), 3);

        // The API says that auth and TLS are on, and nothing about the logins.
        let (_, info) = api(&server, "GET", "/api/info", None).await;
        assert_eq!(info["smtp"]["auth"], true);
        assert_eq!(info["smtp"]["tls"], wire.flag());
        let info = info.to_string();
        assert!(!info.contains("s3cret") && !info.contains("pipeline") && !info.contains("$2"));
    }
}

#[tokio::test]
async fn auth_file_passwords_are_refused_in_plain_text_unless_allowed() {
    let dir = tempfile::tempdir().unwrap();
    let users = auth_file(dir.path());
    let users = users.to_str().unwrap();
    let login = format!("AUTH PLAIN {}", BASE64.encode("\0shop\0s3cret"));

    let server = Server::start(
        Clock::system(),
        &["--smtp-auth-file", users, "--smtp-tls", "starttls"],
    )
    .await;
    let mut client = connect(&server).await;
    client.send("EHLO app.test").await;
    let refused = client.send(&login).await;
    assert!(refused.starts_with("538 "), "{refused}");
    // CRAM-MD5 never sends the password, so it needs no TLS.
    assert!(client.cram_md5("ci", "pipeline").await.starts_with("235 "));

    let flags = ["--smtp-auth-file", users, "--smtp-auth-allow-insecure"];
    let server = Server::start(Clock::system(), &flags).await;
    let mailer = server.mailer(None);
    let error = send(&mailer, "app@example.test", &TO, &eml("No login", &[]))
        .await
        .unwrap_err();
    assert!(error.contains("530") || error.contains("5.7.0"), "{error}");
    let mut client = connect(&server).await;
    client.send("EHLO app.test").await;
    assert!(client.send(&login).await.starts_with("235 "));
}

#[tokio::test]
async fn the_self_signed_certificate_is_made_once_and_a_given_one_replaces_it() {
    use clap::Parser as _;
    use mailroom_server::config::{Cli, Command};
    use mailroom_server::smtp_listener;

    let dir = tempfile::tempdir().unwrap();
    let args = |extra: &[&str]| {
        let mut args = vec!["mailroom", "serve", "--smtp-tls", "starttls"];
        args.extend(extra);
        let Command::Serve(args) = Cli::try_parse_from(args).unwrap().command else {
            unreachable!("parsed serve")
        };
        args
    };
    // The first use makes the pair, the second reads the same files.
    smtp_listener::config(&args(&[]), dir.path()).unwrap();
    let (cert, key) = (
        dir.path().join("tls/smtp-cert.pem"),
        dir.path().join("tls/smtp-key.pem"),
    );
    let made = (std::fs::read(&cert).unwrap(), std::fs::read(&key).unwrap());
    smtp_listener::config(&args(&[]), dir.path()).unwrap();
    assert!(made == (std::fs::read(&cert).unwrap(), std::fs::read(&key).unwrap()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(
            std::fs::metadata(&key).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    // A server started with that pair as its own certificate presents it.
    let flags = [
        "--smtp-tls",
        "implicit",
        "--smtp-tls-cert",
        cert.to_str().unwrap(),
        "--smtp-tls-key",
        key.to_str().unwrap(),
    ];
    let server = Server::start(Clock::system(), &flags).await;
    assert!(!server.state.store.data_dir().join("tls").exists());
    let mut client = tls_client(&server, Wire::Implicit, &made.0).await;
    assert!(client.send("NOOP").await.starts_with("250 "));

    // What cannot work fails at startup, without quoting the key.
    let fails = |extra: &[&str]| {
        format!(
            "{:#}",
            smtp_listener::config(&args(extra), dir.path()).unwrap_err()
        )
    };
    assert!(fails(&["--smtp-tls-cert", cert.to_str().unwrap()]).contains("go together"));
    let swapped = fails(&[
        "--smtp-tls-cert",
        key.to_str().unwrap(),
        "--smtp-tls-key",
        cert.to_str().unwrap(),
    ]);
    assert!(
        swapped.contains("SMTP TLS cannot use") && !swapped.contains("PRIVATE KEY"),
        "{swapped}"
    );
    let users = dir.path().join("hashed-only");
    std::fs::write(
        &users,
        format!("shop:{}\n", bcrypt::hash("s3cret", 4).unwrap()),
    )
    .unwrap();
    let Command::Serve(plain) = Cli::try_parse_from([
        "mailroom",
        "serve",
        "--smtp-auth-file",
        users.to_str().unwrap(),
    ])
    .unwrap()
    .command
    else {
        unreachable!("parsed serve")
    };
    let error = format!(
        "{:#}",
        smtp_listener::config(&plain, dir.path()).unwrap_err()
    );
    assert!(error.contains("needs TLS"), "{error}");
}

#[tokio::test]
async fn chaos_set_over_the_api_fails_the_next_session_of_that_inbox_only() {
    let server = Server::start(Clock::system(), &[]).await;
    let flaky = server.mailer(Some(("flaky", Mechanism::Plain)));
    let calm = server.mailer(Some(("calm", Mechanism::Login)));
    send(&flaky, "app@example.test", &TO, &eml("Before", &[]))
        .await
        .unwrap();
    let mut events = server.state.hub.subscribe();

    let rcpt_451 = json!({ "chaos": { "rcpt_to": { "code": 451, "probability": 100 } } });
    let (status, inbox) = api(&server, "PATCH", "/api/inboxes/Flaky", Some(rcpt_451)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(inbox["chaos"], true);
    assert_eq!(inbox["settings"]["chaos"]["rcpt_to"]["code"], 451);
    assert_eq!(inbox["settings"]["chaos"]["mail_from"], Value::Null);
    assert_eq!(inbox["settings"]["max_messages"], 1000);
    let updated = events.try_recv().unwrap();
    assert!(matches!(&updated.event, Event::InboxUpdated { inbox } if inbox.as_str() == "flaky"));

    // Every send to the inbox fails with 451, with no restart in between. Others pass.
    for n in 0..5 {
        let error = send(&flaky, "app@example.test", &TO, &eml("Chaos", &[]))
            .await
            .unwrap_err();
        assert!(error.contains("451"), "send {n}: {error}");
        send(&calm, "app@example.test", &TO, &eml("Calm", &[]))
            .await
            .unwrap();
    }
    assert_eq!(server.messages(Some("flaky")).await.len(), 1);
    assert_eq!(server.messages(Some("calm")).await.len(), 5);
    let (_, list) = api(&server, "GET", "/api/inboxes", None).await;
    let chaos: Vec<_> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|inbox| {
            (
                inbox["name"].as_str().unwrap(),
                inbox["chaos"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(chaos, [("calm", false), ("flaky", true)]);

    // Switching it off applies to the next session too.
    let (status, inbox) = api(
        &server,
        "PATCH",
        "/api/inboxes/flaky",
        Some(json!({ "chaos": {} })),
    )
    .await;
    assert_eq!((status, &inbox["chaos"]), (StatusCode::OK, &json!(false)));
    send(&flaky, "app@example.test", &TO, &eml("After", &[]))
        .await
        .unwrap();

    // The other settings change through the same call, and a lower cap takes its mail at once.
    let (_, inbox) = api(
        &server,
        "PATCH",
        "/api/inboxes/calm",
        Some(json!({ "max_messages": 2, "max_age_hours": null, "plus_address_tags": false })),
    )
    .await;
    assert_eq!(inbox["total"], 2);
    assert_eq!(
        inbox["settings"],
        json!({ "max_messages": 2, "max_age_hours": null, "plus_address_tags": false, "chaos": { "mail_from": null, "rcpt_to": null, "auth": null } })
    );
    let (_, read) = api(&server, "GET", "/api/inboxes/calm", None).await;
    assert_eq!(read, inbox);

    // Out of range values and unknown inboxes are errors.
    let bad = json!({ "chaos": { "auth": { "code": 250, "probability": 10 } } });
    let (status, error) = api(&server, "PATCH", "/api/inboxes/flaky", Some(bad)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(error["error"]["details"]["field"], "chaos.auth.code");
    let (status, _) = api(
        &server,
        "PATCH",
        "/api/inboxes/flaky",
        Some(json!({ "max_messages": 0 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = api(&server, "GET", "/api/inboxes/nobody", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// A trigger below 100 percent fails the same sends on every run. Run with
/// `--features dev-clock`, which seeds the dice.
#[cfg(feature = "dev-clock")]
#[tokio::test]
async fn a_chaos_probability_fails_the_same_sends_on_every_run() {
    let mut runs = Vec::new();
    for _ in 0..2 {
        let server = Server::start(Clock::system(), &[]).await;
        let half = json!({ "chaos": { "mail_from": { "code": 421, "probability": 50 } } });
        api(&server, "PATCH", "/api/inboxes/flaky", Some(half)).await;
        let mut client = connect(&server).await;
        client
            .send(&format!("AUTH PLAIN {}", BASE64.encode("\0flaky\0any")))
            .await;
        let mut failed = Vec::new();
        for _ in 0..40 {
            let reply = client.send("MAIL FROM:<app@example.test>").await;
            failed.push(reply.starts_with("421 "));
            client.send("RSET").await;
        }
        runs.push(failed);
    }
    let failures = runs[0].iter().filter(|failed| **failed).count();
    assert!((10..=30).contains(&failures), "{failures} of 40");
    assert_eq!(runs[0], runs[1]);
}

/// A message whose body is one line of `len` bytes.
fn one_line_message(n: usize, len: usize) -> String {
    let line: String = (0..len)
        .map(|i| char::from(b'a' + ((i + n) % 26) as u8))
        .collect();
    format!("Subject: Long {n}\r\n\r\n{line}\r\n")
}

const TRANSACTION: &str = "MAIL FROM:<app@example.test>\r\nRCPT TO:<user@example.test>\r\nDATA\r\n";

/// The milestone 05 benchmark stalled at about the 58th 50 KB one-line message of a session:
/// code extraction took a second for each. Both ways a sender can write them arrive complete
/// and in seconds: everything at once without reading a reply, which fills the socket
/// buffers many times over, and one message per reply.
#[tokio::test]
async fn long_one_line_messages_arrive_complete_pipelined_and_one_at_a_time() {
    const MESSAGES: usize = 60;
    const LINE: usize = 50 * 1024;
    let server = Server::start(Clock::system(), &[]).await;
    let messages: Vec<String> = (0..MESSAGES).map(|n| one_line_message(n, LINE)).collect();

    // Pipelined: one write of 3 MB, read by nobody but the server.
    let stream = TcpStream::connect(server.smtp).await.unwrap();
    let (read, mut write) = stream.into_split();
    let mut replies = Client(BufReader::new(read));
    assert!(replies.reply().await.starts_with("220 "));
    let mut wire = String::from("EHLO bench.test\r\n");
    for message in &messages {
        wire.push_str(TRANSACTION);
        wire.push_str(message);
        wire.push_str(".\r\n");
    }
    wire.push_str("QUIT\r\n");
    let writer = tokio::spawn(async move {
        write.write_all(wire.as_bytes()).await.unwrap();
        write
    });
    assert!(replies.reply().await.starts_with("250 "));
    for n in 0..MESSAGES {
        for expected in ["250 2.1.0", "250 2.1.5", "354 ", "250 2.0.0 Ok: queued as"] {
            let reply = replies.reply().await;
            assert!(reply.starts_with(expected), "message {n}: {reply}");
        }
    }
    assert!(replies.reply().await.starts_with("221 "));
    drop(writer.await.unwrap());

    // One at a time: the body goes out after the 354, the next message after the 250.
    let mut client = connect(&server).await;
    for (n, message) in messages.iter().enumerate() {
        client.write(TRANSACTION).await;
        for expected in ["250 2.1.0", "250 2.1.5", "354 "] {
            assert!(client.reply().await.starts_with(expected), "message {n}");
        }
        client.write(&format!("{message}.\r\n")).await;
        let reply = client.reply().await;
        assert!(reply.starts_with("250 2.0.0 Ok: queued as"), "{n}: {reply}");
    }

    // Both sessions stored every message byte for byte, in order.
    let stored = server.messages(None).await;
    assert_eq!(stored.len(), 2 * MESSAGES);
    for (index, summary) in stored.iter().rev().enumerate() {
        let raw = server.state.store.raw(summary.id).await.unwrap().unwrap();
        assert!(
            raw == messages[index % MESSAGES].as_bytes(),
            "message {index} changed in transit"
        );
    }
}
