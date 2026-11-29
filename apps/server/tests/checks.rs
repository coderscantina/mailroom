//! The HTML check and link check endpoints through the router, and the privacy rule: no
//! request leaves the machine on ingest or when the Checks tab opens, only when the user
//! runs the link check.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use clap::Parser;
use http_body_util::BodyExt;
use mailroom_server::clock::Clock;
use mailroom_server::config::{Cli, Command};
use mailroom_server::http::{Access, Ctx, WebSource, router};
use mailroom_server::hub::Event;
use mailroom_server::state::State;
use serde_json::Value;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;
use tower::ServiceExt;

struct App {
    router: Router,
    state: Arc<State>,
    _data: tempfile::TempDir,
}

async fn app() -> App {
    let data = tempfile::tempdir().unwrap();
    let dir = data.path().to_str().unwrap().to_owned();
    let args = [
        "mailroom",
        "serve",
        "--data-dir",
        &dir,
        "--disk-reserve",
        "0",
    ];
    let Command::Serve(args) = Cli::try_parse_from(args).unwrap().command else {
        unreachable!("parsed serve")
    };
    let state = State::new(args, Clock::system()).await.unwrap();
    let ctx = Ctx {
        state: Arc::clone(&state),
        access: Access::default(),
        http_addr: "127.0.0.1:8025".parse().unwrap(),
        web: WebSource::Dir(tempfile::tempdir().unwrap().keep()),
    };
    App {
        router: router(ctx),
        state,
        _data: data,
    }
}

impl App {
    async fn call(&self, method: Method, path: &str, body: Body) -> (StatusCode, Vec<u8>) {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, "localhost:8025")
            .header(header::CONTENT_TYPE, "message/rfc822")
            .body(body)
            .unwrap();
        let response = self.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, body.to_vec())
    }

    async fn json(&self, method: Method, path: &str) -> Value {
        let (status, body) = self.call(method, path, Body::empty()).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "{path}: {}",
            String::from_utf8_lossy(&body)
        );
        serde_json::from_slice(&body).unwrap()
    }

    async fn ingest(&self, raw: String) -> String {
        let (status, body) = self
            .call(Method::POST, "/api/messages", Body::from(raw))
            .await;
        assert_eq!(status, StatusCode::CREATED);
        let summary: Value = serde_json::from_slice(&body).unwrap();
        summary["id"].as_str().unwrap().to_owned()
    }
}

/// A local HTTP server that counts every connection and answers 200.
async fn counting_server() -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let hits = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&hits);
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            counted.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(async move {
                let mut buf = [0u8; 2048];
                let _ = socket.read(&mut buf).await;
                let reply = "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                let _ = socket.write_all(reply.as_bytes()).await;
            });
        }
    });
    (base, hits)
}

/// An HTML mail whose links, image and stylesheet all point at `base`.
fn mail(base: &str) -> String {
    format!(
        "From: App <app@example.test>\r\nTo: ada@example.test\r\nSubject: Links\r\n\
         List-Unsubscribe: <{base}/unsubscribe>\r\nContent-Type: text/html; charset=utf-8\r\n\r\n\
         <html><head><link rel=\"stylesheet\" href=\"{base}/style.css\"></head><body>\
         <img src=\"{base}/logo.png\"><a href=\"{base}/verify?token=abc\">Verify</a>\
         <p>Or open {base}/plain</p></body></html>\r\n"
    )
}

#[tokio::test]
async fn no_request_leaves_until_the_link_check_runs() {
    let app = app().await;
    let (base, hits) = counting_server().await;
    let id = app.ingest(mail(&base)).await;
    // Everything the reader and the Checks tab read.
    for path in [
        "",
        "/html",
        "/html?remote=1",
        "/links",
        "/codes",
        "/html-check",
        "/link-check",
    ] {
        let (status, _) = app
            .call(
                Method::GET,
                &format!("/api/messages/{id}{path}"),
                Body::empty(),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{path}");
    }
    tokio::task::yield_now().await;
    assert_eq!(
        hits.load(Ordering::SeqCst),
        0,
        "a request left before the link check ran"
    );

    let checked = app
        .json(Method::POST, &format!("/api/messages/{id}/link-check"))
        .await;
    assert_eq!(checked["items"].as_array().unwrap().len(), 3);
    assert_eq!(checked["items"][0]["skipped"], true, "the verify link");
    assert_eq!(
        hits.load(Ordering::SeqCst),
        2,
        "the verify link got no request"
    );

    let all = app
        .json(
            Method::POST,
            &format!("/api/messages/{id}/link-check?include_one_time=true"),
        )
        .await;
    assert_eq!(all["items"][0]["skipped"], false);
    assert_eq!(hits.load(Ordering::SeqCst), 5);
}

#[tokio::test]
async fn a_link_check_is_stored_and_announced() {
    let app = app().await;
    let (base, _) = counting_server().await;
    let id = app.ingest(mail(&base)).await;
    let mut events = app.state.hub.subscribe();

    let ran = app
        .json(
            Method::POST,
            &format!("/api/messages/{id}/link-check?include_one_time=true"),
        )
        .await;
    let items = ran["items"].as_array().unwrap();
    assert!(
        items
            .iter()
            .all(|item| item["ok"] == true && item["status"] == 200)
    );
    assert_eq!(items[0]["url"], format!("{base}/verify?token=abc"));
    let published = events.recv().await.unwrap();
    let expected = Event::MessageLinkChecked {
        id: id.parse().unwrap(),
    };
    assert_eq!(published.event, expected);

    let stored = app
        .json(Method::GET, &format!("/api/messages/{id}/link-check"))
        .await;
    assert_eq!(stored, ran);
}

#[tokio::test]
async fn the_html_check_needs_an_html_body() {
    let app = app().await;
    let html = app.ingest(mail("http://127.0.0.1:9")).await;
    let check = app
        .json(Method::GET, &format!("/api/messages/{html}/html-check"))
        .await;
    assert_eq!(
        check["dataset_revision"],
        "cb8109c3f8658e003aa064b47a71b232ddc28d39"
    );
    assert!(
        check["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| issue["feature"] == "html-link")
    );

    let text = app
        .ingest("From: a@example.test\r\nSubject: Text\r\n\r\nHello\r\n".to_owned())
        .await;
    let (status, _) = app
        .call(
            Method::GET,
            &format!("/api/messages/{text}/html-check"),
            Body::empty(),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
