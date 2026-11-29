//! Release through a real relay: a second Mailroom's SMTP listener stands in for it, so what
//! it stores is exactly what the release sent. Also the allowlist and the relay password,
//! which must never reach the logs, the API or SQLite.

mod common;

use std::io::Write as _;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use clap::Parser as _;
use common::{Server, eml, mailer, send};
use http_body_util::BodyExt as _;
use mailroom_api::{Id, TlsMode};
use mailroom_server::clock::Clock;
use mailroom_server::config::{Cli, Command, RelayAuth, RelayConfig};
use mailroom_server::http::{Access, Ctx, WebSource, router};
use mailroom_server::smtp_listener;
use mailroom_server::state::State;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tower::ServiceExt as _;

const PASSWORD: &str = "relay-pw-7f3a91c2d4";

/// A server whose relay is `relay`, with its HTTP router and SMTP on a free port.
struct Sender {
    state: Arc<State>,
    router: Router,
    smtp: std::net::SocketAddr,
    dir: tempfile::TempDir,
}

impl Sender {
    async fn start(relay: Option<RelayConfig>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("data");
        let data_dir = data_dir.to_str().unwrap();
        let args = [
            "mailroom",
            "serve",
            "--data-dir",
            data_dir,
            "--disk-reserve",
            "0",
        ];
        let Command::Serve(mut args) = Cli::try_parse_from(args).unwrap().command else {
            unreachable!("parsed serve")
        };
        args.relay = relay;
        let state = State::new(args, Clock::system()).await.unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let smtp = listener.local_addr().unwrap();
        tokio::spawn(smtp_listener::serve(listener, Arc::clone(&state)));
        let ctx = Ctx {
            state: Arc::clone(&state),
            access: Access::default(),
            http_addr: "127.0.0.1:8025".parse().unwrap(),
            web: WebSource::Dir(dir.path().to_owned()),
        };
        Self {
            state,
            router: router(ctx),
            smtp,
            dir,
        }
    }

    async fn call(&self, method: Method, path: &str, body: Option<Value>) -> (StatusCode, String) {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, "localhost:8025")
            .header(header::CONTENT_TYPE, "application/json")
            .body(body.map_or(Body::empty(), |body| Body::from(body.to_string())))
            .unwrap();
        let response = self.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    async fn release(&self, id: Id, body: Value) -> (StatusCode, Value) {
        let path = format!("/api/messages/{id}/release");
        let (status, text) = self.call(Method::POST, &path, Some(body)).await;
        (status, serde_json::from_str(&text).unwrap())
    }
}

fn relay_to(smtp: std::net::SocketAddr, allowed: &[&str]) -> RelayConfig {
    RelayConfig {
        host: smtp.ip().to_string(),
        port: Some(smtp.port()),
        tls: TlsMode::None,
        auth: RelayAuth::Plain,
        username: None,
        password_file: None,
        allowed_recipients: allowed
            .iter()
            .map(|pattern| (*pattern).to_owned())
            .collect(),
        from: None,
        subject_prefix: None,
    }
}

const RAW: &str = "From: Shop <shop@example.test>\r\nTo: qa@example.test\r\n\
     Subject: Your receipt\r\nX-Trace: keep . me\r\n\r\nLine one\r\n.leading dot\r\n\r\nThanks\r\n";

#[tokio::test]
async fn a_release_sends_the_stored_bytes_apart_from_from_and_subject() {
    let target = Server::start(Clock::system(), &[]).await;
    let sender = Sender::start(Some(relay_to(target.smtp, &["*"]))).await;
    let id = send(
        &mailer(sender.smtp, None),
        "shop@example.test",
        &["qa@example.test"],
        RAW.as_bytes(),
    )
    .await
    .unwrap();
    let stored = sender.state.store.raw(id).await.unwrap().unwrap();
    let mut events = sender.state.hub.subscribe();

    let (status, release) = sender.release(id, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{release}");
    assert_eq!(release["to"], json!(["qa@example.test"]));
    assert!(release["reply"].as_str().unwrap().starts_with("250"));
    let delivered = target.messages(None).await;
    let raw = target
        .state
        .store
        .raw(delivered[0].id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(raw, stored, "the relay got the stored bytes unchanged");
    let event = events.recv().await.unwrap().event.clone();
    assert_eq!(event.name(), "message.released");

    let changed = json!({ "to": ["dev@example.test"], "from": "QA <qa@corp.test>", "subject_prefix": "[staging]" });
    let (status, _) = sender.release(id, changed).await;
    assert_eq!(status, StatusCode::OK);
    let delivered = target.messages(None).await;
    let raw = target
        .state
        .store
        .raw(delivered[0].id)
        .await
        .unwrap()
        .unwrap();
    let expected = RAW
        .replace("From: Shop <shop@example.test>", "From: QA <qa@corp.test>")
        .replace("Subject: Your receipt", "Subject: [staging] Your receipt");
    assert_eq!(String::from_utf8(raw).unwrap(), expected);

    let detail = sender.state.store.detail(id).await.unwrap().unwrap();
    assert_eq!(detail.releases.len(), 2);
    assert_eq!(
        detail.releases[1].from.as_deref(),
        Some("QA <qa@corp.test>")
    );
}

#[tokio::test]
async fn a_recipient_outside_the_allowlist_is_refused_before_connecting() {
    let watched = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let relay = relay_to(watched.local_addr().unwrap(), &["*@example.test"]);
    let sender = Sender::start(Some(relay)).await;
    let id = send(
        &mailer(sender.smtp, None),
        "shop@example.test",
        &["qa@example.test", "boss@elsewhere.test"],
        eml("Hi", &[]).as_slice(),
    )
    .await
    .unwrap();

    let (status, body) = sender.release(id, json!({})).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "release_blocked");
    assert_eq!(
        body["error"]["details"]["recipients"],
        json!(["boss@elsewhere.test"])
    );
    let connected = tokio::time::timeout(std::time::Duration::from_millis(200), watched.accept());
    assert!(connected.await.is_err(), "the relay saw a connection");
    let detail = sender.state.store.detail(id).await.unwrap().unwrap();
    assert!(detail.releases.is_empty());

    let unconfigured = Sender::start(None).await;
    let other = send(
        &mailer(unconfigured.smtp, None),
        "shop@example.test",
        &["qa@example.test"],
        eml("Hi", &[]).as_slice(),
    )
    .await
    .unwrap();
    let (status, body) = unconfigured.release(other, json!({})).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], "relay_not_configured");
}

/// Everything any test in this file logs, at every level.
fn logs() -> &'static Arc<Mutex<Vec<u8>>> {
    static LOGS: OnceLock<Arc<Mutex<Vec<u8>>>> = OnceLock::new();
    LOGS.get_or_init(|| {
        let logs = Arc::new(Mutex::new(Vec::new()));
        let writer = Arc::clone(&logs);
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_ansi(false)
            .with_writer(move || LogWriter(Arc::clone(&writer)))
            .init();
        logs
    })
}

struct LogWriter(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for LogWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn the_relay_password_never_reaches_logs_the_api_or_sqlite() {
    let logs = logs();
    let target = Server::start(Clock::system(), &[]).await;
    let secrets = tempfile::tempdir().unwrap();
    let password_file = secrets.path().join("relay-password");
    std::fs::File::create(&password_file)
        .unwrap()
        .write_all(format!("{PASSWORD}\n").as_bytes())
        .unwrap();
    let relay = RelayConfig {
        username: Some("relay-user".into()),
        password_file: Some(password_file),
        ..relay_to(target.smtp, &["*"])
    };
    let sender = Sender::start(Some(relay)).await;
    tracing::info!("startup state: {:?}", sender.state.relay);
    let id = send(
        &mailer(sender.smtp, None),
        "shop@example.test",
        &["qa@example.test"],
        eml("Secret check", &[]).as_slice(),
    )
    .await
    .unwrap();

    let (status, release) = sender.release(id, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{release}");
    // The relay saw the login: the password was used, just never shown.
    assert_eq!(target.messages(None).await[0].inbox.as_str(), "relay-user");
    let mut answers = vec![release.to_string()];
    for path in [
        "/api/info",
        "/api/openapi.json",
        &format!("/api/messages/{id}"),
    ] {
        let (status, body) = sender.call(Method::GET, path, None).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        answers.push(body);
    }
    assert!(answers[1].contains("relay-user"), "info shows the relay");
    for answer in &answers {
        assert!(!answer.contains(PASSWORD), "the API answered the password");
    }

    sender.state.store.close().await;
    let database = sqlite_bytes(&sender.dir.path().join("data"));
    assert!(!database.is_empty());
    assert!(
        !contains(&database, PASSWORD.as_bytes()),
        "SQLite holds the password"
    );

    let logged = logs.lock().unwrap().clone();
    assert!(contains(&logged, b"released"), "the release was logged");
    assert!(contains(&logged, b"<redacted>"));
    assert!(
        !contains(&logged, PASSWORD.as_bytes()),
        "a log line holds the password"
    );
}

/// Every file of the database: the main file, its log and anything SQLite left beside them.
fn sqlite_bytes(dir: &Path) -> Vec<u8> {
    let mut bytes = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_file() {
            bytes.extend(std::fs::read(path).unwrap());
        }
    }
    bytes
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}
