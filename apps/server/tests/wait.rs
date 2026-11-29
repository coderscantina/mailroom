//! Wait, assert, links and codes through the router, with mail sent over real SMTP.

mod common;

use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use common::{Server, send};
use http_body_util::BodyExt;
use mailroom_server::clock::Clock;
use mailroom_server::http::{Access, Ctx, WebSource, router};
use serde_json::{Value, json};
use tower::ServiceExt;

const RESET: &str = "Reset your password: https://shop.test/reset/abcdefghijklmnop\r\n\
    Your code is 482913.";

struct App {
    server: Server,
    router: Router,
}

async fn app() -> App {
    let server = Server::start(Clock::system(), &[]).await;
    let ctx = Ctx {
        state: server.state.clone(),
        access: Access::default(),
        http_addr: "127.0.0.1:8025".parse().unwrap(),
        web: WebSource::Dir(tempfile::tempdir().unwrap().keep()),
    };
    App {
        router: router(ctx),
        server,
    }
}

impl App {
    async fn mail(&self, subject: &str, body: &str) -> String {
        let raw = format!(
            "From: Shop <noreply@shop.test>\r\nTo: bob@example.test\r\nX-Inbox: shop\r\n\
             Subject: {subject}\r\n\r\n{body}\r\n"
        );
        let mailer = self.server.mailer(None);
        send(
            &mailer,
            "noreply@shop.test",
            &["bob@example.test"],
            raw.as_bytes(),
        )
        .await
        .unwrap()
        .to_string()
    }

    async fn call(&self, request: Request<Body>) -> (StatusCode, Value) {
        let response = self.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&body).unwrap())
    }

    async fn get(&self, path: &str) -> (StatusCode, Value) {
        let request = Request::get(path)
            .header(header::HOST, "localhost")
            .body(Body::empty())
            .unwrap();
        self.call(request).await
    }

    async fn assert(&self, body: Value) -> Value {
        let request = Request::post("/api/assert")
            .header(header::HOST, "localhost")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let (status, verdict) = self.call(request).await;
        assert_eq!(status, StatusCode::OK, "{verdict}");
        verdict
    }
}

#[tokio::test]
async fn a_wait_started_before_the_send_returns_that_message_with_its_code() {
    let app = app().await;
    let waiting = app.get("/api/wait?inbox=shop&extract=code&timeout=5s");
    let sending = async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        app.mail("Plain", "Hello").await;
        app.mail("Reset", RESET).await
    };
    let ((status, result), id) = tokio::join!(waiting, sending);
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["messages"][0]["id"], json!(id));
    assert_eq!(result["code"], json!("482913"));
    assert_eq!(
        result["link"],
        json!("https://shop.test/reset/abcdefghijklmnop")
    );
}

#[tokio::test]
async fn a_wait_after_an_older_match_ignores_it_unless_since_reaches_back() {
    let app = app().await;
    let old = app.mail("Reset", RESET).await;
    let (status, error) = app.get("/api/wait?inbox=shop&timeout=300ms").await;
    assert_eq!(status, StatusCode::REQUEST_TIMEOUT);
    assert_eq!(error["error"]["code"], json!("wait_timeout"));
    assert_eq!(
        error["error"]["details"],
        json!({ "matched": 0, "timeout_ms": 300 })
    );

    let (_, result) = app.get("/api/wait?inbox=shop&since=2m").await;
    assert_eq!(result["messages"][0]["id"], json!(old));
    let newer = app.mail("Second", "Hello").await;
    let (_, result) = app.get(&format!("/api/wait?inbox=shop&since={old}")).await;
    assert_eq!(result["messages"][0]["id"], json!(newer));
    let (_, result) = app.get("/api/wait?inbox=Shop&since=0&count=2").await;
    let ids: Vec<&Value> = result["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| &m["id"])
        .collect();
    assert_eq!(ids, [&json!(old), &json!(newer)]);
    assert_eq!(result["code"], Value::Null);
}

#[tokio::test]
async fn wait_parameters_are_checked_before_anything_waits() {
    let app = app().await;
    for (path, code) in [
        ("/api/wait?inbox=shop&q=form:x", "invalid_query"),
        ("/api/wait?inbox=shop&timeout=121s", "invalid_request"),
        ("/api/wait?inbox=shop&count=0", "invalid_request"),
        ("/api/wait?inbox=shop&since=soon", "invalid_request"),
        ("/api/wait?inbox=--", "invalid_request"),
        ("/api/wait", "invalid_request"),
    ] {
        let (status, error) = app.get(path).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{path}");
        assert_eq!(error["error"]["code"], json!(code), "{path}");
    }
}

#[tokio::test]
async fn assert_reasons_name_what_was_expected_and_what_was_found() {
    let app = app().await;
    let id = app
        .mail("Welcome", "Confirm: https://shop.test/confirm?t=1")
        .await;

    let verdict = app
        .assert(json!({ "inbox": "shop", "q": "to:bob", "expect": "none" }))
        .await;
    assert_eq!(
        verdict,
        json!({
            "pass": false,
            "reason": format!("expected no message matching \"to:bob\" in inbox \"shop\", found 1 ({id})"),
            "matched": 1,
            "message_id": id,
        })
    );
    let verdict = app
        .assert(json!({ "inbox": "shop", "expect": { "has_link_kind": "reset" } }))
        .await;
    assert_eq!(verdict["pass"], json!(false));
    assert_eq!(
        verdict["reason"],
        json!(
            "expected a link of kind reset in the newest message in inbox \"shop\", found links of kind verify"
        )
    );
    let verdict = app
        .assert(json!({ "inbox": "shop", "expect": { "count": 2 } }))
        .await;
    assert_eq!(
        verdict["reason"],
        json!("expected 2 messages in inbox \"shop\", found 1")
    );
    let verdict = app
        .assert(json!({ "inbox": "shop", "expect": { "body_contains": "CONFIRM:" } }))
        .await;
    assert_eq!(verdict["pass"], json!(true));
    let verdict = app
        .assert(json!({ "inbox": "shop", "q": "subject:nothing", "within": "200ms", "expect": "has_code" }))
        .await;
    assert_eq!(
        verdict["reason"],
        json!(
            "expected a message matching \"subject:nothing\" in inbox \"shop\" within 200ms, none arrived"
        )
    );
}

#[tokio::test]
async fn an_assert_with_a_window_passes_when_the_mail_arrives_in_it() {
    let app = app().await;
    let asserting = app.assert(json!({
        "inbox": "shop",
        "since": "now",
        "within": "5s",
        "expect": { "subject_contains": "reset" },
    }));
    let sending = async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        app.mail("Reset your password", RESET).await
    };
    let (verdict, id) = tokio::join!(asserting, sending);
    assert_eq!(verdict["pass"], json!(true), "{verdict}");
    assert_eq!(verdict["message_id"], json!(id));
}

#[tokio::test]
async fn links_and_codes_are_listed_per_message_and_for_latest() {
    let app = app().await;
    let id = app.mail("Reset", RESET).await;
    let (status, links) = app.get(&format!("/api/messages/{id}/links")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        links,
        json!({ "items": [{
            "url": "https://shop.test/reset/abcdefghijklmnop",
            "text": "",
            "source": "text",
            "kind": "reset",
            "primary": true,
        }] })
    );
    let (_, none) = app
        .get("/api/messages/latest/links?inbox=shop&kind=verify")
        .await;
    assert_eq!(none, json!({ "items": [] }));
    let (_, codes) = app.get("/api/messages/latest/codes?inbox=shop").await;
    assert_eq!(
        codes,
        json!({ "items": [{ "value": "482913", "confidence": "high", "primary": true }] })
    );
    let (status, _) = app.get("/api/messages/latest/codes?inbox=empty").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = app.get("/api/messages/nope/links").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
