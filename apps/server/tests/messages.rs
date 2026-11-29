//! The message resources through the router: ingest, lists, search, one message with its
//! raw bytes, parts and sandboxed HTML, the read flag, deletes and their live events.

use std::sync::Arc;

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
use serde_json::{Value, json};
use tower::ServiceExt;

struct App {
    router: Router,
    state: Arc<State>,
    _data: tempfile::TempDir,
}

struct Answer {
    status: StatusCode,
    headers: axum::http::HeaderMap,
    body: Vec<u8>,
}

impl Answer {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap()
    }

    fn header(&self, name: &str) -> &str {
        self.headers.get(name).unwrap().to_str().unwrap()
    }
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
    let web = WebSource::Dir(tempfile::tempdir().unwrap().keep());
    let ctx = Ctx {
        state: Arc::clone(&state),
        access: Access::default(),
        http_addr: "127.0.0.1:8025".parse().unwrap(),
        web,
    };
    App {
        router: router(ctx),
        state,
        _data: data,
    }
}

impl App {
    async fn call(&self, method: Method, path: &str, body: Body, content_type: &str) -> Answer {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, "localhost:8025")
            .header(header::CONTENT_TYPE, content_type)
            .body(body)
            .unwrap();
        let response = self.router.clone().oneshot(request).await.unwrap();
        Answer {
            status: response.status(),
            headers: response.headers().clone(),
            body: response
                .into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes()
                .to_vec(),
        }
    }

    async fn get(&self, path: &str) -> Answer {
        self.call(Method::GET, path, Body::empty(), "text/plain")
            .await
    }

    async fn json(&self, method: Method, path: &str, body: Value) -> Answer {
        let body = Body::from(body.to_string());
        self.call(method, path, body, "application/json").await
    }

    /// Ingests a fixture and returns its id.
    async fn post(&self, fixture: &str, query: &str) -> String {
        let path = format!(
            "{}/../../fixtures/mail/{fixture}.eml",
            env!("CARGO_MANIFEST_DIR")
        );
        let raw = std::fs::read(path).unwrap();
        let answer = self
            .call(
                Method::POST,
                &format!("/api/messages{query}"),
                Body::from(raw),
                "message/rfc822",
            )
            .await;
        assert_eq!(answer.status, StatusCode::CREATED, "{fixture}");
        answer.json()["id"].as_str().unwrap().to_owned()
    }
}

fn subjects(page: &Value) -> Vec<&str> {
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["subject"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn ingest_routes_like_smtp_and_lists_search_by_inbox_and_query() {
    let app = app().await;
    app.post("laravel-password-reset", "?inbox=Shop").await;
    app.post(
        "nodemailer-otp",
        "?inbox=auth&from=app%40ci.test&to=qa%40ci.test",
    )
    .await;
    app.post("plain-text", "").await;

    let shop = app.get("/api/inboxes/SHOP/messages").await.json();
    assert_eq!(subjects(&shop), ["Reset Password Notification"]);
    let all = app.get("/api/messages?limit=2").await.json();
    assert_eq!(
        (
            all["total"].as_u64(),
            all["items"].as_array().unwrap().len()
        ),
        (Some(3), 2)
    );
    let next = all["next_cursor"].as_str().unwrap();
    let rest = app
        .get(&format!("/api/messages?before={next}"))
        .await
        .json();
    assert_eq!(rest["items"].as_array().unwrap().len(), 1);
    let reset = app.get("/api/messages?q=reset%20password").await.json();
    assert_eq!(subjects(&reset), ["Reset Password Notification"]);

    let latest = app.get("/api/messages/latest?inbox=auth").await.json();
    assert_eq!(
        latest["envelope"],
        json!({ "mail_from": "app@ci.test", "rcpt_to": ["qa@ci.test"] })
    );
    assert_eq!(latest["bcc"][0]["address"], "qa@ci.test");

    let bad = app.get("/api/messages?q=form%3Aalice").await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        bad.json()["error"]["details"],
        json!({ "position": 0, "length": 4, "expected": "a field name" })
    );
    let wrong_type = app
        .call(Method::POST, "/api/messages", Body::from("x"), "text/plain")
        .await;
    assert_eq!(wrong_type.status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(
        app.get("/api/messages?limit=501").await.status,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn one_message_serves_its_detail_raw_parts_and_sandboxed_html() {
    let app = app().await;
    let id = app.post("related-cid-images", "").await;

    let detail = app
        .get(&format!("/api/messages/{}", id.to_lowercase()))
        .await
        .json();
    assert_eq!(detail["id"], id.as_str());
    assert_eq!(detail["parts"][0]["part"], "0");
    assert_eq!(detail["attachments"].as_array().unwrap().len(), 2);

    let html = app.get(&format!("/api/messages/{id}/html")).await;
    assert_eq!(html.header("content-type"), "text/html; charset=utf-8");
    let policy = html.header("content-security-policy");
    assert!(policy.starts_with("sandbox allow-popups") && policy.ends_with("img-src data:"));
    assert!(
        String::from_utf8(html.body)
            .unwrap()
            .contains("data:image/png;base64,")
    );
    let remote = app.get(&format!("/api/messages/{id}/html?remote=1")).await;
    assert!(
        remote
            .header("content-security-policy")
            .ends_with("img-src data: https: http:")
    );

    let raw = app.get(&format!("/api/messages/{id}/raw?download=1")).await;
    assert_eq!(raw.header("content-type"), "message/rfc822");
    assert!(
        raw.header("content-disposition")
            .contains(&format!("{id}.eml"))
    );
    assert!(raw.body.starts_with(b"From: Example Billing"));

    let logo = app
        .get(&format!("/api/messages/{id}/parts/2?download=1"))
        .await;
    assert_eq!(logo.header("content-type"), "image/png");
    assert!(
        logo.header("content-security-policy")
            .starts_with("sandbox;")
    );
    assert!(logo.header("content-disposition").contains("logo.png"));
    let text = app.get(&format!("/api/messages/{id}/parts/1.1")).await;
    assert_eq!(text.header("content-type"), "text/plain; charset=utf-8");
    assert_eq!(
        app.get(&format!("/api/messages/{id}/parts/0")).await.status,
        StatusCode::NOT_FOUND
    );

    let plain = app.post("plain-text", "").await;
    assert_eq!(
        app.get(&format!("/api/messages/{plain}/html")).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        app.get("/api/messages/latest?inbox=none").await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        app.get("/api/messages/nope").await.status,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn read_flags_and_deletes_change_the_counts_and_publish_events() {
    let app = app().await;
    let first = app.post("laravel-password-reset", "?inbox=shop").await;
    let second = app.post("nodemailer-otp", "?inbox=shop").await;
    let mut events = app.state.hub.subscribe();

    let both = json!({ "ids": [first], "q": "" });
    assert_eq!(
        app.json(Method::PATCH, "/api/messages", both).await.status,
        StatusCode::BAD_REQUEST
    );
    let read = json!({ "q": "", "inbox": "shop", "read": true });
    let answer = app.json(Method::PATCH, "/api/messages", read).await;
    assert_eq!(answer.json(), json!({ "updated": 2 }));
    let event = events.recv().await.unwrap().event.clone();
    assert!(
        matches!(event, Event::MessageUpdated { ref ids, .. } if ids.len() == 2),
        "{event:?}"
    );

    let answer = app
        .call(
            Method::DELETE,
            &format!("/api/messages?ids={first}"),
            Body::empty(),
            "text/plain",
        )
        .await;
    assert_eq!(answer.json(), json!({ "deleted": 1 }));
    let answer = app
        .call(
            Method::DELETE,
            &format!("/api/messages/{second}"),
            Body::empty(),
            "text/plain",
        )
        .await;
    assert_eq!(answer.status, StatusCode::NO_CONTENT);
    let inboxes = app.get("/api/inboxes").await.json();
    assert_eq!(inboxes["items"][0]["total"], 0);

    app.post("plain-text", "?inbox=shop").await;
    let answer = app
        .call(
            Method::DELETE,
            "/api/inboxes/shop",
            Body::empty(),
            "text/plain",
        )
        .await;
    assert_eq!(answer.status, StatusCode::NO_CONTENT);
    assert_eq!(app.get("/api/inboxes").await.json()["items"], json!([]));
    let mut names = Vec::new();
    while let Ok(published) = events.try_recv() {
        names.push(published.event.name());
    }
    assert!(
        names.ends_with(&["message.deleted", "inbox.deleted"]),
        "{names:?}"
    );
}

#[tokio::test]
async fn rules_put_over_http_tag_the_next_message_and_name_a_bad_rule() {
    let app = app().await;
    let bad = json!({ "items": [
        { "q": "subject:reset", "tags": ["auth"] },
        { "q": "form:alice", "tags": ["x"] },
    ] });
    let answer = app.json(Method::PUT, "/api/inboxes/shop/rules", bad).await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
    let error = &answer.json()["error"];
    assert_eq!(error["code"], "invalid_query");
    assert_eq!(error["details"]["rule"], 1);
    assert_eq!(error["details"]["position"], 0);

    let good = json!({ "items": [{ "q": "subject:reset", "tags": ["Password Reset"] }] });
    let answer = app.json(Method::PUT, "/api/inboxes/Shop/rules", good).await;
    assert_eq!(
        answer.json()["items"],
        json!([{ "q": "subject:reset", "tags": ["password-reset"] }])
    );
    let stored = app.get("/api/inboxes/shop/rules").await.json();
    assert_eq!(stored["items"][0]["tags"], json!(["password-reset"]));
    assert_eq!(
        app.get("/api/inboxes/nobody/rules").await.status,
        StatusCode::NOT_FOUND
    );

    let id = app.post("laravel-password-reset", "?inbox=shop").await;
    let detail = app.get(&format!("/api/messages/{id}")).await.json();
    assert_eq!(detail["tags"], json!(["password-reset"]));
    assert_eq!(detail["releases"], json!([]));
    let tags = app.get("/api/tags?inbox=shop").await.json();
    assert_eq!(
        tags,
        json!({ "items": [{ "name": "password-reset", "count": 1 }] })
    );
}

#[tokio::test]
async fn patch_adds_and_removes_tags_and_refuses_more_than_32() {
    let app = app().await;
    let id = app.post("x-tags-and-x-inbox", "").await;
    let before = app.get(&format!("/api/messages/{id}")).await.json()["tags"].clone();
    let first = before[0].as_str().unwrap().to_owned();
    let mut events = app.state.hub.subscribe();

    let change = json!({ "ids": [id], "add_tags": ["Needs Review"], "remove_tags": [first] });
    let answer = app.json(Method::PATCH, "/api/messages", change).await;
    assert_eq!(answer.json(), json!({ "updated": 1 }));
    let tags = app.get(&format!("/api/messages/{id}")).await.json()["tags"].clone();
    let tags: Vec<&str> = tags
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t.as_str().unwrap())
        .collect();
    assert!(!tags.contains(&first.as_str()));
    assert_eq!(tags.last(), Some(&"needs-review"));
    let event = events.recv().await.unwrap().event.clone();
    assert!(matches!(event, Event::MessageUpdated { .. }), "{event:?}");

    let many: Vec<String> = (0..32).map(|n| format!("t{n}")).collect();
    let answer = app
        .json(
            Method::PATCH,
            "/api/messages",
            json!({ "ids": [id], "add_tags": many }),
        )
        .await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
    assert_eq!(answer.json()["error"]["details"]["field"], "add_tags");
    let after = app.get(&format!("/api/messages/{id}")).await.json()["tags"].clone();
    assert_eq!(after.as_array().unwrap().len(), tags.len());
}
