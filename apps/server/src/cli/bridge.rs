//! `mailroom mcp`: relays MCP between stdio and a running server's `/mcp` (decision 0006).
//! Each line on stdin is one JSON-RPC message and goes out as one POST; each message in the
//! answer goes to stdout as one line. Requests run side by side, so a long
//! `wait_for_message` does not hold up the others. The bridge never opens the data dir.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use hyper::header::{ACCEPT, CONTENT_TYPE, HeaderName};
use hyper::{Method, StatusCode};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::sync::mpsc;
use tokio::task::{AbortHandle, JoinSet};

use super::client::Client;

const PROTOCOL_VERSION: HeaderName = HeaderName::from_static("mcp-protocol-version");
const SESSION_ID: HeaderName = HeaderName::from_static("mcp-session-id");
/// The method and the tool, prompt or resource it names, which 2026-07-28 requires as
/// headers next to the body (SEP-2243).
const METHOD: HeaderName = HeaderName::from_static("mcp-method");
const NAME: HeaderName = HeaderName::from_static("mcp-name");
/// Where a 2026-07-28 request names its protocol version.
const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";

/// What the HTTP side needs to remember between messages.
#[derive(Default)]
struct Session {
    /// The version `initialize` settled on, sent as `MCP-Protocol-Version` from then on.
    protocol: Option<String>,
    /// Only a server in session mode sends one.
    id: Option<String>,
}

/// Relays until stdin closes, then lets the requests still running answer and exits. A
/// client that wants out sooner ends the process, as the MCP stdio shutdown does.
pub async fn run(client: Client) -> anyhow::Result<()> {
    let (out, mut lines_out) = mpsc::unbounded_channel::<String>();
    let writer = tokio::spawn(async move {
        let mut stdout = tokio::io::stdout();
        while let Some(line) = lines_out.recv().await {
            stdout.write_all(line.as_bytes()).await?;
            stdout.write_all(b"\n").await?;
            stdout.flush().await?;
        }
        std::io::Result::Ok(())
    });

    let session = Arc::new(Mutex::new(Session::default()));
    let mut tasks = JoinSet::new();
    // Running requests by their JSON-RPC id, so `notifications/cancelled` can stop one.
    let mut running: HashMap<String, AbortHandle> = HashMap::new();
    let mut stdin = BufReader::new(tokio::io::stdin()).lines();
    while let Some(line) = stdin.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }
        let message: Value = match serde_json::from_str(&line) {
            Ok(message) => message,
            Err(error) => {
                let _ = out.send(rpc_error(
                    &Value::Null,
                    -32700,
                    &format!("not JSON: {error}"),
                ));
                continue;
            }
        };
        if message["method"] == "notifications/cancelled" {
            // Dropping the HTTP request ends the wait on the server.
            if let Some(task) = running.remove(&message["params"]["requestId"].to_string()) {
                task.abort();
            }
            continue;
        }
        running.retain(|_, task| !task.is_finished());
        let id = message
            .get("id")
            .filter(|_| message.get("method").is_some());
        let key = id.map(Value::to_string);
        let task = tasks.spawn(relay(
            client.clone(),
            Arc::clone(&session),
            message,
            out.clone(),
        ));
        if let Some(key) = key {
            running.insert(key, task);
        }
        // Reap what finished, so the set does not grow over a long session.
        while tasks.try_join_next().is_some() {}
    }
    while tasks.join_next().await.is_some() {}
    drop(out);
    writer.await??;
    Ok(())
}

/// Posts one message and writes every message of the answer to stdout.
async fn relay(
    client: Client,
    session: Arc<Mutex<Session>>,
    message: Value,
    out: mpsc::UnboundedSender<String>,
) {
    let id = message.get("id").cloned().unwrap_or(Value::Null);
    let is_request = message.get("method").is_some() && !id.is_null();
    let is_initialize = message["method"] == "initialize";
    let mut headers = vec![
        (ACCEPT, "application/json, text/event-stream".to_owned()),
        (CONTENT_TYPE, "application/json".to_owned()),
    ];
    {
        let session = session.lock().unwrap_or_else(|e| e.into_inner());
        let version = match is_initialize {
            true => message["params"]["protocolVersion"].as_str(),
            false => message["params"]["_meta"][META_VERSION]
                .as_str()
                .or(session.protocol.as_deref()),
        };
        if let Some(version) = version {
            headers.push((PROTOCOL_VERSION, version.to_owned()));
        }
        if let Some(session_id) = &session.id {
            headers.push((SESSION_ID, session_id.clone()));
        }
    }
    if let Some(method) = message["method"].as_str() {
        headers.push((METHOD, method.to_owned()));
        if let Some(name) = named(method, &message["params"]) {
            headers.push((NAME, name.to_owned()));
        }
    }
    let body = message.to_string().into_bytes();
    let reply = match client.send(Method::POST, "/mcp", &headers, body).await {
        Ok(reply) => reply,
        Err(error) => {
            if is_request {
                let _ = out.send(rpc_error(&id, -32000, &format!("{error:#}")));
            }
            return;
        }
    };
    if let Some(session_id) = reply.headers.get(&SESSION_ID).and_then(|v| v.to_str().ok()) {
        session.lock().unwrap_or_else(|e| e.into_inner()).id = Some(session_id.to_owned());
    }
    let is_stream = reply
        .headers
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/event-stream"));
    let messages: Vec<Value> = match is_stream {
        true => events(&reply.body),
        false => serde_json::from_slice(&reply.body).into_iter().collect(),
    };
    // A 401 or 403 from the access guard is an API error body, not JSON-RPC.
    let messages: Vec<Value> = messages
        .into_iter()
        .flat_map(|message| match message {
            Value::Array(batch) => batch,
            message => vec![message],
        })
        .filter(|message| message.get("jsonrpc").is_some())
        .collect();
    if messages.is_empty() {
        if is_request {
            let reason = match reply.status {
                StatusCode::ACCEPTED => "the server sent no answer".to_owned(),
                _ => reply.error_message(),
            };
            let _ = out.send(rpc_error(&id, -32000, &format!("Mailroom: {reason}")));
        }
        return;
    }
    for message in messages {
        if is_initialize && let Some(version) = message["result"]["protocolVersion"].as_str() {
            session.lock().unwrap_or_else(|e| e.into_inner()).protocol = Some(version.to_owned());
        }
        let _ = out.send(message.to_string());
    }
}

/// What `Mcp-Name` carries for `method`. Only plain ASCII goes out, which covers every
/// Mailroom tool name; other values would need the header's Base64 form.
fn named<'a>(method: &str, params: &'a Value) -> Option<&'a str> {
    let key = match method {
        "tools/call" | "prompts/get" => "name",
        "resources/read" | "resources/subscribe" | "resources/unsubscribe" => "uri",
        "tasks/get" | "tasks/update" | "tasks/cancel" => "taskId",
        _ => return None,
    };
    params[key]
        .as_str()
        .filter(|name| name.bytes().all(|b| (0x21..=0x7e).contains(&b)))
}

/// The JSON messages in the `data` of a server-sent event stream.
fn events(body: &[u8]) -> Vec<Value> {
    let text = String::from_utf8_lossy(body);
    let mut messages = Vec::new();
    let mut data = String::new();
    for line in text.lines().chain([""]) {
        if let Some(value) = line.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(value.strip_prefix(' ').unwrap_or(value));
        } else if line.is_empty() && !data.is_empty() {
            messages.extend(serde_json::from_str::<Value>(&data).ok());
            data.clear();
        }
    }
    messages
}

fn rpc_error(id: &Value, code: i64, message: &str) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }).to_string()
}
