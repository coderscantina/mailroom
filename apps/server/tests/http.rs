//! The HTTP router through its real interface: requests in, responses out. Store reads that
//! milestone 02 has not built yet answer 500; these tests only rely on the guard, the routes,
//! SSE and the web files.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use clap::Parser;
use http_body_util::BodyExt;
use mailroom_api::InboxName;
use mailroom_server::clock::Clock;
use mailroom_server::config::{Cli, Command};
use mailroom_server::http::{Access, Ctx, WebSource, router};
use mailroom_server::hub::Event;
use mailroom_server::state::State;
use serde_json::Value;
use tower::ServiceExt;

struct App {
    router: Router,
    state: Arc<State>,
    _data: tempfile::TempDir,
}

async fn app(access: Access, web: WebSource) -> App {
    let data = tempfile::tempdir().unwrap();
    let dir = data.path().to_str().unwrap().to_owned();
    let Command::Serve(args) = Cli::try_parse_from(["mailroom", "serve", "--data-dir", &dir])
        .unwrap()
        .command
    else {
        unreachable!("parsed serve")
    };
    let state = State::new(args, Clock::system()).await.unwrap();
    let ctx = Ctx {
        state: Arc::clone(&state),
        access,
        http_addr: "127.0.0.1:8025".parse().unwrap(),
        web,
    };
    App {
        router: router(ctx),
        state,
        _data: data,
    }
}

async fn open() -> App {
    let empty = tempfile::tempdir().unwrap().keep();
    app(Access::default(), WebSource::Dir(empty)).await
}

fn get(path: &str) -> axum::http::request::Builder {
    Request::get(path).header(header::HOST, "localhost:8025")
}

async fn send(app: &App, request: Request<Body>) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let response = app.router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    (status, headers, body)
}

async fn error_code(app: &App, request: Request<Body>) -> (StatusCode, String) {
    let (status, _, body) = send(app, request).await;
    let json: Value = serde_json::from_slice(&body).unwrap();
    (status, json["error"]["code"].as_str().unwrap().to_owned())
}

#[tokio::test]
async fn unknown_api_paths_and_methods_are_json_errors() {
    let app = open().await;
    let not_found = error_code(&app, get("/api/nope").body(Body::empty()).unwrap()).await;
    assert_eq!(not_found, (StatusCode::NOT_FOUND, "not_found".into()));
    let request = Request::put("/api/info")
        .header(header::HOST, "localhost")
        .body(Body::empty())
        .unwrap();
    let wrong = error_code(&app, request).await;
    assert_eq!(
        wrong,
        (StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed".into())
    );
}

#[tokio::test]
async fn foreign_hosts_and_origins_are_refused() {
    let app = open().await;
    let rebinding = Request::get("/api/inboxes")
        .header(header::HOST, "evil.test:8025")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        error_code(&app, rebinding).await,
        (StatusCode::FORBIDDEN, "forbidden_host".into())
    );
    let cross = get("/api/inboxes")
        .header(header::ORIGIN, "http://evil.test")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        error_code(&app, cross).await,
        (StatusCode::FORBIDDEN, "forbidden_host".into())
    );
    let same = get("/healthz")
        .header(header::ORIGIN, "http://localhost:8025")
        .body(Body::empty())
        .unwrap();
    assert_ne!(send(&app, same).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_cross_site_request_to_the_api_is_refused_and_a_same_origin_one_passes() {
    let app = open().await;
    let cross = get("/api/messages")
        .header("sec-fetch-site", "cross-site")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        error_code(&app, cross).await,
        (StatusCode::FORBIDDEN, "forbidden_host".into())
    );
    let same = get("/api/messages")
        .header("sec-fetch-site", "same-origin")
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&app, same).await.0, StatusCode::OK);
    let framed_ui = get("/")
        .header("sec-fetch-site", "cross-site")
        .body(Body::empty())
        .unwrap();
    assert_ne!(send(&app, framed_ui).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_token_guards_the_api_and_the_session_cookie_carries_it() {
    let empty = tempfile::tempdir().unwrap().keep();
    let app = app(Access::with_token("s3cret"), WebSource::Dir(empty)).await;

    let bare = error_code(&app, get("/api/inboxes").body(Body::empty()).unwrap()).await;
    assert_eq!(bare, (StatusCode::UNAUTHORIZED, "unauthorized".into()));
    let events = get("/api/events?topics=inboxes")
        .body(Body::empty())
        .unwrap();
    assert_eq!(error_code(&app, events).await.0, StatusCode::UNAUTHORIZED);
    let bearer = get("/api/openapi.json")
        .header(header::AUTHORIZATION, "Bearer s3cret")
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&app, bearer).await.0, StatusCode::OK);
    // Health and the UI's files need no token.
    assert_ne!(
        send(&app, get("/healthz").body(Body::empty()).unwrap())
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        send(&app, get("/").body(Body::empty()).unwrap()).await.0,
        StatusCode::OK
    );

    let sign_in = |token: &str| {
        get("/api/session")
            .method("POST")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(format!(r#"{{"token":"{token}"}}"#)))
            .unwrap()
    };
    assert_eq!(
        error_code(&app, sign_in("wrong")).await.0,
        StatusCode::UNAUTHORIZED
    );
    let (status, headers, _) = send(&app, sign_in("s3cret")).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let cookie = headers[header::SET_COOKIE].to_str().unwrap();
    assert!(
        cookie.starts_with("mailroom_session=s3cret;") && cookie.contains("HttpOnly"),
        "{cookie}"
    );
    let with_cookie = get("/api/openapi.json")
        .header(header::COOKIE, "mailroom_session=s3cret")
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&app, with_cookie).await.0, StatusCode::OK);
}

#[tokio::test]
async fn json_bodies_over_a_mebibyte_are_refused() {
    let app = open().await;
    let big = format!(r#"{{"token":"{}"}}"#, "x".repeat(1024 * 1024 + 1));
    let request = get("/api/session")
        .method("POST")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(big))
        .unwrap();
    assert_eq!(
        error_code(&app, request).await,
        (StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large".into())
    );
    let malformed = get("/api/session")
        .method("POST")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{"))
        .unwrap();
    assert_eq!(error_code(&app, malformed).await.1, "invalid_request");
}

#[tokio::test]
async fn openapi_lists_the_routes() {
    let app = open().await;
    let (status, _, body) = send(&app, get("/api/openapi.json").body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::OK);
    let document: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(document["openapi"], "3.1.0");
    for path in [
        "/api/info",
        "/api/inboxes",
        "/api/session",
        "/api/events",
        "/healthz",
    ] {
        assert!(document["paths"][path].is_object(), "{path}");
    }
    assert!(document["components"]["schemas"]["InboxCounts"].is_object());
}

fn shop() -> InboxName {
    InboxName::normalize("shop").unwrap()
}

fn counts(total: u32) -> Event {
    Event::InboxCounts {
        inbox: shop(),
        total,
        unread: total,
    }
}

/// Reads frames until `count` events (not keepalive comments) arrived.
async fn read_events(body: &mut Body, count: usize) -> Vec<(String, String, Value)> {
    let mut text = String::new();
    let mut events = Vec::new();
    while events.len() < count {
        let frame = tokio::time::timeout(Duration::from_secs(2), body.frame())
            .await
            .expect("an SSE frame within 2s")
            .unwrap()
            .unwrap();
        text.push_str(std::str::from_utf8(&frame.into_data().unwrap()).unwrap());
        while let Some(end) = text.find("\n\n") {
            let block: String = text.drain(..end + 2).collect();
            let field = |name: &str| {
                block.lines().find_map(|line| {
                    line.strip_prefix(&format!("{name}:"))
                        .map(|v| v.trim().to_owned())
                })
            };
            if let (Some(id), Some(event), Some(data)) =
                (field("id"), field("event"), field("data"))
            {
                events.push((id, event, serde_json::from_str(&data).unwrap()));
            }
        }
    }
    events
}

async fn stream(app: &App, topics: &str, last_event_id: Option<&str>) -> Body {
    let mut request = get(&format!("/api/events?topics={topics}"));
    if let Some(id) = last_event_id {
        request = request.header("last-event-id", id);
    }
    let response = app
        .router
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "text/event-stream"
    );
    response.into_body()
}

#[tokio::test]
async fn sse_delivers_live_events_of_the_subscribed_topics() {
    let app = open().await;
    let hub = app.state.hub.clone();
    let boot = hub.boot().to_owned();
    let mut body = stream(&app, "inboxes", None).await;

    hub.publish(Event::InboxChanged { inbox: shop() });
    hub.publish(counts(1));
    let events = read_events(&mut body, 1).await;
    assert_eq!(events[0].0, format!("{boot}:2"));
    assert_eq!(events[0].1, "inbox.counts");
    assert_eq!(
        events[0].2,
        serde_json::json!({ "inbox": "shop", "total": 1, "unread": 1 })
    );
}

#[tokio::test]
async fn sse_resumes_from_last_event_id_or_resyncs() {
    let app = open().await;
    let hub = app.state.hub.clone();
    let boot = hub.boot().to_owned();
    for total in 1..=3 {
        hub.publish(counts(total));
    }

    let mut resumed = stream(&app, "inboxes,inbox:shop", Some(&format!("{boot}:1"))).await;
    let replayed = read_events(&mut resumed, 2).await;
    let ids: Vec<&str> = replayed.iter().map(|e| e.0.as_str()).collect();
    assert_eq!(ids, [format!("{boot}:2"), format!("{boot}:3")]);
    hub.publish(Event::InboxChanged { inbox: shop() });
    let live = read_events(&mut resumed, 1).await;
    assert_eq!(
        (live[0].0.as_str(), live[0].1.as_str()),
        (format!("{boot}:4").as_str(), "inbox.changed")
    );

    let mut restarted = stream(&app, "inboxes", Some("01OTHERBOOT:3")).await;
    let resync = read_events(&mut restarted, 1).await;
    assert_eq!(resync[0].1, "resync");
    assert_eq!(resync[0].2, serde_json::json!({ "topic": "inboxes" }));
    assert_eq!(resync[0].0, format!("{boot}:4"));
}

#[tokio::test]
async fn sse_rejects_malformed_topics() {
    let app = open().await;
    let request = get("/api/events?topics=inboxes,tags")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        error_code(&app, request).await,
        (StatusCode::BAD_REQUEST, "invalid_request".into())
    );
}

#[tokio::test]
async fn web_files_are_served_precompressed_with_client_routes_on_index() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("assets")).unwrap();
    std::fs::write(
        dir.path().join("index.html"),
        "<!doctype html><title>app</title>",
    )
    .unwrap();
    std::fs::write(dir.path().join("assets/app-1a2b.js"), "console.log(1)").unwrap();
    std::fs::write(dir.path().join("assets/app-1a2b.js.br"), "BROTLI").unwrap();
    let app = app(Access::default(), WebSource::Dir(dir.path().to_owned())).await;

    let (status, headers, body) = send(
        &app,
        get("/assets/app-1a2b.js")
            .header(header::ACCEPT_ENCODING, "gzip, br")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_ENCODING], "br");
    assert_eq!(
        headers[header::CACHE_CONTROL],
        "public, max-age=31536000, immutable"
    );
    assert_eq!(body, b"BROTLI");

    let (_, headers, body) = send(
        &app,
        get("/assets/app-1a2b.js").body(Body::empty()).unwrap(),
    )
    .await;
    assert!(headers.get(header::CONTENT_ENCODING).is_none());
    assert_eq!(body, b"console.log(1)");

    let (status, headers, body) = send(&app, get("/inbox/shop").body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CACHE_CONTROL], "no-cache");
    assert!(
        String::from_utf8(body)
            .unwrap()
            .contains("<title>app</title>")
    );

    for missing in ["/assets/old-9z.js", "/logo.png", "/../Cargo.toml"] {
        assert_eq!(
            send(&app, get(missing).body(Body::empty()).unwrap())
                .await
                .0,
            StatusCode::NOT_FOUND,
            "{missing}"
        );
    }
}

#[tokio::test]
async fn without_a_web_build_a_placeholder_says_how_to_make_one() {
    let app = open().await;
    let (status, _, body) = send(&app, get("/").body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::OK);
    assert!(String::from_utf8(body).unwrap().contains("bun run build"));
}
