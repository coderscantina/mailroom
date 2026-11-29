//! The security rules of decision 0005 on every route at once: the bind rule at startup, the
//! token, the `Host` and `Origin` checks, and the policy mail is served under. The routes
//! come from the OpenAPI document, so a new one is covered the day it is added.

mod live;

use std::collections::HashMap;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use clap::Parser as _;
use http_body_util::BodyExt as _;
use live::{BIN, Live};
use mailroom_server::clock::Clock;
use mailroom_server::config::{Cli, Command as Subcommand};
use mailroom_server::http::{Access, Ctx, WebSource, openapi_json, router};
use mailroom_server::state::State;
use serde_json::Value;
use tower::ServiceExt as _;

const TOKEN: &str = "tok-4f1c9a7e2b5d8c3a";
const HOST: &str = "localhost:8025";

struct App {
    router: Router,
    _state: Arc<State>,
    _data: tempfile::TempDir,
}

struct Answer {
    status: StatusCode,
    headers: HeaderMap,
    body: Vec<u8>,
}

impl Answer {
    fn error_code(&self) -> String {
        let body: Value = serde_json::from_slice(&self.body).unwrap_or_default();
        body["error"]["code"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    }

    fn header(&self, name: &str) -> &str {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
    }
}

async fn app(access: Access) -> App {
    let data = tempfile::tempdir().unwrap();
    let dir = data.path().join("data");
    let args = [
        "mailroom",
        "serve",
        "--data-dir",
        dir.to_str().unwrap(),
        "--disk-reserve",
        "0",
    ];
    let Subcommand::Serve(args) = Cli::try_parse_from(args).unwrap().command else {
        unreachable!("parsed serve")
    };
    let state = State::new(args, Clock::system()).await.unwrap();
    let ctx = Ctx {
        state: Arc::clone(&state),
        access,
        http_addr: "127.0.0.1:8025".parse().unwrap(),
        web: WebSource::Dir(data.path().to_owned()),
    };
    App {
        router: router(ctx),
        _state: state,
        _data: data,
    }
}

impl App {
    /// One request with exactly these headers. No `Host` unless `headers` has one.
    async fn call(&self, method: &Method, path: &str, headers: &[(&str, &str)]) -> Answer {
        self.send(method, path, headers, Body::empty()).await
    }

    async fn send(
        &self,
        method: &Method,
        path: &str,
        headers: &[(&str, &str)],
        body: Body,
    ) -> Answer {
        let mut request = Request::builder().method(method).uri(path);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let response = self
            .router
            .clone()
            .oneshot(request.body(body).unwrap())
            .await
            .unwrap();
        let (parts, body) = response.into_parts();
        // An event stream never ends: its status and headers are the answer.
        let streams = parts
            .headers
            .get(header::CONTENT_TYPE)
            .is_some_and(|value| value == "text/event-stream");
        let body = match streams {
            true => Vec::new(),
            false => body.collect().await.unwrap().to_bytes().to_vec(),
        };
        Answer {
            status: parts.status,
            headers: parts.headers,
            body,
        }
    }

    /// Stores `raw` with these credentials and returns the message id.
    async fn ingest(&self, raw: &str, headers: &[(&str, &str)]) -> String {
        let mut headers = headers.to_vec();
        headers.extend([("host", HOST), ("content-type", "message/rfc822")]);
        let body = Body::from(raw.replace('\n', "\r\n"));
        let answer = self
            .send(&Method::POST, "/api/messages?inbox=shop", &headers, body)
            .await;
        assert_eq!(answer.status, StatusCode::CREATED);
        let summary: Value = serde_json::from_slice(&answer.body).unwrap();
        summary["id"].as_str().unwrap().to_owned()
    }
}

/// Every documented route with its path parameters filled in, plus `/mcp` and paths under
/// `/api` and `/mcp` that no route has.
fn routes(id: &str) -> Vec<(Method, String)> {
    let document: Value = serde_json::from_str(&openapi_json()).unwrap();
    let mut routes = Vec::new();
    for (path, methods) in document["paths"].as_object().unwrap() {
        let path = path
            .replace("{id}", id)
            .replace("{inbox}", "shop")
            .replace("{part}", "1");
        assert!(!path.contains('{'), "an unknown path parameter in {path}");
        for method in methods.as_object().unwrap().keys() {
            let method = Method::from_bytes(method.to_uppercase().as_bytes()).unwrap();
            routes.push((method, path.clone()));
        }
    }
    for path in ["/api/messages", "/api/events", "/api/wait"] {
        assert!(routes.iter().any(|(_, known)| known == path), "{path}");
    }
    for suffix in ["/raw", "/html", "/parts/1", "/release", "/link-check"] {
        let path = format!("/api/messages/{id}{suffix}");
        assert!(routes.iter().any(|(_, known)| *known == path), "{path}");
    }
    for method in [Method::POST, Method::GET, Method::DELETE] {
        routes.push((method, "/mcp".to_owned()));
    }
    for path in ["/api", "/api/nope", "/mcp/", "/mcp/nope"] {
        routes.push((Method::GET, path.to_owned()));
    }
    routes
}

const PLAIN: &str = "From: App <app@example.test>\nTo: bob@example.test\nSubject: Hello\n\nHello\n";

#[tokio::test]
async fn every_route_but_health_and_sign_in_needs_the_token() {
    let app = app(Access::with_token(TOKEN)).await;
    let bearer = format!("Bearer {TOKEN}");
    let cookie = format!("theme=dark; mailroom_session={TOKEN}");
    let id = app.ingest(PLAIN, &[("authorization", &bearer)]).await;

    for (method, path) in routes(&id) {
        let open = path == "/healthz" || (method == Method::POST && path == "/api/session");
        let refused = [
            vec![("host", HOST)],
            vec![("host", HOST), ("authorization", "Bearer wrong")],
            vec![("host", HOST), ("authorization", TOKEN)],
            vec![("host", HOST), ("cookie", "mailroom_session=wrong")],
        ];
        for headers in refused {
            let answer = app.call(&method, &path, &headers).await;
            if open {
                assert_ne!(answer.status, StatusCode::UNAUTHORIZED, "{method} {path}");
                continue;
            }
            assert_eq!(
                (answer.status, answer.error_code().as_str()),
                (StatusCode::UNAUTHORIZED, "unauthorized"),
                "{method} {path} with {headers:?}"
            );
            assert_eq!(answer.header("www-authenticate"), "Bearer");
        }
        // Reads are safe to repeat with the token: both ways of sending it get past the guard.
        if method == Method::GET {
            for credentials in [("authorization", bearer.as_str()), ("cookie", &cookie)] {
                let answer = app
                    .call(&method, &path, &[("host", HOST), credentials])
                    .await;
                assert_ne!(answer.status, StatusCode::UNAUTHORIZED, "{method} {path}");
                assert_ne!(answer.status, StatusCode::FORBIDDEN, "{method} {path}");
            }
        }
    }

    // The UI's files hold no mail and load without the token, so the token prompt can show.
    let shell = app.call(&Method::GET, "/", &[("host", HOST)]).await;
    assert_eq!(shell.status, StatusCode::OK);
    assert!(shell.header("content-type").starts_with("text/html"));
}

#[tokio::test]
async fn every_route_refuses_a_foreign_host_and_a_foreign_origin() {
    let open = app(Access::default()).await;
    let id = open.ingest(PLAIN, &[]).await;
    let mut all = routes(&id);
    all.extend([
        (Method::GET, "/".to_owned()),
        (Method::GET, "/inboxes/shop".to_owned()),
        (Method::GET, "/assets/app.js".to_owned()),
    ]);

    for (method, path) in &all {
        let refused = [
            // A page that rebinds its own name to this machine.
            vec![("host", "evil.test:8025")],
            vec![("host", "127.0.0.1.evil.test:8025")],
            vec![],
            // A page on another origin, and the sandboxed mail frame, whose origin is `null`.
            vec![("host", HOST), ("origin", "http://evil.test")],
            vec![("host", HOST), ("origin", "http://localhost:3000")],
            vec![("host", HOST), ("origin", "null")],
        ];
        for headers in refused {
            let answer = open.call(method, path, &headers).await;
            assert_eq!(
                (answer.status, answer.error_code().as_str()),
                (StatusCode::FORBIDDEN, "forbidden_host"),
                "{method} {path} with {headers:?}"
            );
        }
    }
    // The app's own origin passes, on a read that changes nothing.
    let own = [("host", HOST), ("origin", "http://localhost:8025")];
    let answer = open.call(&Method::GET, "/api/inboxes", &own).await;
    assert_eq!(answer.status, StatusCode::OK);

    // With a token any host name is fine, but a signed-in browser on another origin is not.
    let guarded = app(Access::with_token(TOKEN)).await;
    let cookie = format!("mailroom_session={TOKEN}");
    for (method, path) in &all {
        let headers = [
            ("host", "mailroom.lan:8025"),
            ("origin", "http://evil.test"),
            ("cookie", cookie.as_str()),
        ];
        let answer = guarded.call(method, path, &headers).await;
        assert_eq!(answer.status, StatusCode::FORBIDDEN, "{method} {path}");
    }
}

/// A message whose body and attachments would all run a script if a browser let them.
const HOSTILE: &str = "From: attacker@example.test\nTo: bob@example.test\nSubject: Hostile\n\
MIME-Version: 1.0\nContent-Type: multipart/mixed; boundary=\"b\"\n\n\
--b\nContent-Type: text/html; charset=utf-8\n\n\
<script>alert(1)</script><img src=\"https://tracker.example.test/p.gif\" onerror=\"alert(2)\">\n\
--b\nContent-Type: text/html\nContent-Disposition: attachment; filename=\"page.html\"\n\n\
<script>alert(3)</script>\n\
--b\nContent-Type: image/svg+xml\nContent-Disposition: attachment; filename=\"x.svg\"\n\n\
<svg xmlns=\"http://www.w3.org/2000/svg\" onload=\"alert(4)\"><script>alert(5)</script></svg>\n\
--b\nContent-Type: application/xhtml+xml\nContent-Disposition: attachment; filename=\"x.xhtml\"\n\n\
<html xmlns=\"http://www.w3.org/1999/xhtml\"><script>alert(6)</script></html>\n\
--b--\n";

/// The directives of a Content-Security-Policy by name.
fn directives(policy: &str) -> HashMap<&str, Vec<&str>> {
    policy
        .split(';')
        .filter_map(|directive| {
            let mut words = directive.split_ascii_whitespace();
            Some((words.next()?, words.collect()))
        })
        .collect()
}

#[tokio::test]
async fn served_mail_never_gets_a_policy_that_runs_scripts_or_loads_remote_content() {
    let app = app(Access::default()).await;
    let id = app.ingest(HOSTILE, &[]).await;
    let host = [("host", HOST)];
    let get = async |path: &str| {
        let answer = app
            .call(&Method::GET, &format!("/api/messages/{id}{path}"), &host)
            .await;
        assert_eq!(answer.status, StatusCode::OK, "{path}");
        answer
    };

    let detail: Value = serde_json::from_slice(&get("").await.body).unwrap();
    let mut served = vec!["/html".to_owned(), "/raw".to_owned()];
    let attachments = detail["attachments"].as_array().unwrap();
    assert_eq!(attachments.len(), 3);
    for attachment in attachments {
        let part = attachment["part"].as_str().unwrap();
        served.push(format!("/parts/{part}"));
        served.push(format!("/parts/{part}?download=1"));
    }
    for path in &served {
        let answer = get(path).await;
        assert_eq!(answer.header("x-content-type-options"), "nosniff", "{path}");
        let policy = directives(answer.header("content-security-policy"));
        let sandbox = policy.get("sandbox").unwrap_or_else(|| panic!("{path}"));
        assert!(
            !sandbox
                .iter()
                .any(|flag| matches!(*flag, "allow-scripts" | "allow-same-origin")),
            "{path}: {sandbox:?}"
        );
        assert_eq!(policy["default-src"], ["'none'"], "{path}");
        assert_eq!(policy["img-src"], ["data:"], "{path}");
        for source in [
            "script-src",
            "connect-src",
            "frame-src",
            "object-src",
            "font-src",
        ] {
            assert!(!policy.contains_key(source), "{path} sets {source}");
        }
        assert!(
            !policy["style-src"]
                .iter()
                .any(|source| source.contains(':')),
            "{path} loads stylesheets from the network"
        );
    }
    // The attachments keep their own type, so the policy is what stops them.
    let page = get(&served[2]).await;
    assert_eq!(page.header("content-type"), "text/html");

    // Remote images are the one thing `remote=1` adds, and the sender learns no referrer.
    let remote = get("/html?remote=1").await;
    let policy = directives(remote.header("content-security-policy"));
    assert_eq!(policy["img-src"], ["data:", "https:", "http:"]);
    assert_eq!(policy["default-src"], ["'none'"]);
    assert_eq!(
        policy["sandbox"],
        directives(get("/html").await.header("content-security-policy"))["sandbox"]
    );
    assert!(!policy.contains_key("script-src"));
    assert_eq!(remote.header("referrer-policy"), "no-referrer");
}

/// Runs `mailroom serve` with these flags and waits for it to give up. A server that starts
/// instead is stopped and fails the test.
fn refused_start(flags: &[&str], env: &[(&str, &str)], config: &str) -> String {
    let dir = tempfile::tempdir().unwrap();
    let config_file = dir.path().join("config.toml");
    std::fs::write(&config_file, config).unwrap();
    let data_dir = dir.path().join("data");
    let mut command = Command::new(BIN);
    command
        .arg("serve")
        .arg("--config")
        .arg(&config_file)
        .arg("--data-dir")
        .arg(&data_dir)
        .args(flags)
        .env_remove("MAILROOM_TOKEN")
        .env_remove("MAILROOM_TOKEN_FILE")
        .env_remove("MAILROOM_CONFIG")
        .envs(env.iter().copied())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut process = command.spawn().unwrap();
    let started = Instant::now();
    while process.try_wait().unwrap().is_none() {
        if started.elapsed() > Duration::from_secs(20) {
            let _ = process.kill();
            panic!("serve {flags:?} with {env:?} and {config:?} started");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let output = process.wait_with_output().unwrap();
    assert!(!output.status.success(), "{flags:?}");
    assert!(!data_dir.exists(), "{flags:?} opened the data dir");
    let log = String::from_utf8(output.stderr).unwrap();
    assert!(!log.contains("listening on"), "{log}");
    log
}

#[test]
fn a_bind_other_machines_can_reach_refuses_to_start_without_a_token() {
    let loopback = "127.0.0.1:0";
    let refused = |listener: &str, flags: &[&str], env: &[(&str, &str)], config: &str| {
        let log = refused_start(flags, env, config);
        assert!(log.contains(&format!("{listener} binds to")), "{log}");
        assert!(log.contains("--token-file"), "{log}");
    };
    let http = |addr| ["--smtp-bind", loopback, "--http-bind", addr];
    refused("HTTP", &http("0.0.0.0:0"), &[], "");
    refused("HTTP", &http("[::]:0"), &[], "");
    let smtp = ["--smtp-bind", "0.0.0.0:0", "--http-bind", loopback];
    refused("SMTP", &smtp, &[], "");
    // The address may come from the environment or from config.toml too.
    let env = [("MAILROOM_HTTP_BIND", "0.0.0.0:0")];
    refused("HTTP", &["--smtp-bind", loopback], &env, "");
    let config = "smtp_bind = \"0.0.0.0:0\"\n";
    refused("SMTP", &["--http-bind", loopback], &[], config);
    // A token that is only whitespace is no token.
    let log = refused_start(&http("0.0.0.0:0"), &[("MAILROOM_TOKEN", " ")], "");
    assert!(log.contains("the access token is empty"), "{log}");
}

#[test]
fn the_stdio_bridge_reaches_mcp_only_with_the_token() {
    let live = Live::start_with_token(TOKEN);
    let secrets = tempfile::tempdir().unwrap();
    let token_file = |token: &str| {
        let file = secrets.path().join(token);
        std::fs::write(&file, format!("{token}\n")).unwrap();
        file
    };
    let requests = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"list_inboxes","arguments":{}}}"#,
        "\n",
    );
    let bridge = |token: Option<&str>| {
        let mut command = Command::new(BIN);
        command.args(["mcp", "--url", &live.url]);
        if let Some(token) = token {
            command.arg("--token-file").arg(token_file(token));
        }
        let output = live::run(&mut command, requests.as_bytes());
        let mut answers: Vec<Value> = String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        answers.sort_by_key(|answer| answer["id"].as_u64());
        answers
    };

    for refused in [bridge(None), bridge(Some("wrong"))] {
        assert_eq!(refused.len(), 2);
        for answer in refused {
            assert!(answer.get("result").is_none(), "{answer}");
            let message = answer["error"]["message"].as_str().unwrap();
            assert!(message.contains("needs its access token"), "{message}");
        }
    }
    let answers = bridge(Some(TOKEN));
    assert_eq!(answers[0]["result"]["serverInfo"]["name"], "mailroom");
    assert_eq!(answers[1]["result"]["isError"], false);
    assert!(answers[1]["result"]["structuredContent"]["inboxes"].is_array());
}
