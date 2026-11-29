//! A real MCP client (rmcp) drives every tool against a live `mailroom serve`: once over
//! streamable HTTP at `/mcp`, once through the `mailroom mcp` stdio bridge.

mod live;

use std::time::Duration;

use live::{BIN, Live};
use mailroom_api::{MessageSummary, Page};
use rmcp::model::{CallToolRequestParams, CallToolResult, ProtocolVersion};
use rmcp::service::RunningService;
use rmcp::transport::{StreamableHttpClientTransport, TokioChildProcess};
use rmcp::{ClientLifecycleMode, RoleClient, ServiceExt as _, serve_client_with_lifecycle};
use serde_json::{Value, json};

const RESET: &str = "From: Shop <noreply@shop.test>\r\nTo: Bob <bob@example.test>\r\n\
    Subject: Reset your password\r\n\r\n\
    Reset your password: https://shop.test/reset/abcdefghijklmnop\r\n\
    Your code is 482913.\r\nIt expires in 30 minutes.\r\n";

const NEWSLETTER: &str = "From: Shop <news@shop.test>\r\nTo: bob@example.test\r\n\
    Subject: Winter news\r\nContent-Type: text/html; charset=utf-8\r\n\r\n\
    <html><head><style>p{}</style></head><body><h1>Winter</h1>\
    <p>New hats. <a href=\"https://shop.test/news\">Read more</a></p>\
    <img src=\"https://track.test/p.gif\" alt=\"\"></body></html>\r\n";

type Client = RunningService<RoleClient, ()>;

#[tokio::test(flavor = "multi_thread")]
async fn every_tool_works_over_streamable_http() {
    // The link check turns on reqwest's `rustls-no-provider`, so a plain client needs one.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let relay = Live::start();
    let live = Live::start_with_config(&relay_config(&relay));
    let transport = StreamableHttpClientTransport::from_uri(format!("{}/mcp", live.url));
    let client = ().serve(transport).await.unwrap();
    drive(&client, &live, &relay).await;
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn release_message_is_listed_only_with_a_relay() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let live = Live::start();
    let transport = StreamableHttpClientTransport::from_uri(format!("{}/mcp", live.url));
    let client = ().serve(transport).await.unwrap();
    let tools = client.list_all_tools().await.unwrap();
    assert!(tools.iter().all(|tool| tool.name != "release_message"));
    client.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn every_tool_works_over_the_stdio_bridge() {
    let relay = Live::start();
    let live = Live::start_with_config(&relay_config(&relay));
    let mut command = tokio::process::Command::new(BIN);
    command.args(["mcp", "--url", &live.url]);
    let transport = TokioChildProcess::new(command).unwrap();
    // The stateless 2026-07-28 protocol: every request names its version in `_meta`,
    // which the bridge has to carry over as a header.
    let lifecycle = ClientLifecycleMode::Discover {
        preferred_versions: vec![ProtocolVersion::V_2026_07_28],
    };
    let client = serve_client_with_lifecycle((), transport, lifecycle)
        .await
        .unwrap();
    drive(&client, &live, &relay).await;
    client.cancel().await.unwrap();
}

/// A `config.toml` whose relay is the `relay` server's SMTP listener.
fn relay_config(relay: &Live) -> String {
    format!(
        "[relay]\nhost = \"{}\"\nport = {}\ntls = \"none\"\nallowed_recipients = [\"*@example.test\"]\n",
        relay.smtp.ip(),
        relay.smtp.port()
    )
}

/// `live` has `relay` as its release relay.
async fn drive(client: &Client, live: &Live, relay: &Live) {
    let mut tools: Vec<String> = client
        .list_all_tools()
        .await
        .unwrap()
        .into_iter()
        .inspect(|tool| assert!(tool.output_schema.is_some(), "{} has a schema", tool.name))
        .map(|tool| tool.name.into_owned())
        .collect();
    tools.sort();
    assert_eq!(
        tools,
        [
            "delete_messages",
            "get_code",
            "get_links",
            "get_message",
            "list_inboxes",
            "release_message",
            "search_messages",
            "wait_for_message"
        ]
    );

    // A wait started before the mail is sent returns it with its code and link.
    let waiting = call(
        client,
        "wait_for_message",
        json!({ "inbox": "shop", "extract": "code", "timeout_seconds": 10 }),
    );
    let send = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        post(live, "shop", RESET).await
    };
    let (waited, reset) = tokio::join!(waiting, send);
    let waited = ok(waited);
    assert_eq!(waited["code"], "482913");
    assert_eq!(waited["link"], "https://shop.test/reset/abcdefghijklmnop");
    assert_eq!(waited["message"]["id"], reset.id.to_string());
    assert_eq!(waited["message"]["from"], "Shop <noreply@shop.test>");
    assert_eq!(waited["message"]["to"], json!(["Bob <bob@example.test>"]));

    post(live, "shop", NEWSLETTER).await;
    let inboxes = ok(call(client, "list_inboxes", json!({})).await);
    assert_eq!(inboxes["inboxes"][0]["name"], "shop");
    assert_eq!(inboxes["inboxes"][0]["total"], 2);

    let found = ok(call(client, "search_messages", json!({ "query": "has:code" })).await);
    assert_eq!(found["total"], 1);
    assert_eq!(found["messages"][0]["primary_code"], "482913");

    // HTML-only mail comes back as text, without the style or the tracking pixel.
    let latest = ok(call(
        client,
        "get_message",
        json!({ "id": "latest", "inbox": "shop" }),
    )
    .await);
    assert_eq!(latest["subject"], "Winter news");
    assert_eq!(latest["text_source"], "html");
    assert_eq!(
        latest["text"],
        "Winter\n\nNew hats. Read more (https://shop.test/news)"
    );
    assert_eq!(latest["truncated"], json!([]));
    assert!(latest.get("raw").is_none(), "raw only when asked for");

    // Every body is cut at max_chars and says so.
    let id = reset.id.to_string();
    let full = ok(call(
        client,
        "get_message",
        json!({ "id": id, "include": ["text", "headers", "raw"], "max_chars": 70 }),
    )
    .await);
    assert_eq!(full["truncated"], json!(["text", "raw"]));
    let text = full["text"].as_str().unwrap();
    assert!(
        text.starts_with(
            "Reset your password: https://shop.test/reset/abcdefghijklmnop\n[truncated: "
        ),
        "{text:?}"
    );
    assert!(text.ends_with(&format!("fetch /api/messages/{id}/raw]")));
    assert_eq!(
        full["headers"][2],
        json!({ "name": "Subject", "value": "Reset your password" })
    );
    assert_eq!(
        full["codes"],
        json!([{ "value": "482913", "confidence": "high" }])
    );

    let links = ok(call(client, "get_links", json!({ "id": id, "kind": "reset" })).await);
    assert_eq!(
        links["links"],
        json!([{ "url": "https://shop.test/reset/abcdefghijklmnop", "text": "", "kind": "reset", "primary": true }])
    );
    let code = ok(call(client, "get_code", json!({ "id": id })).await);
    assert_eq!(code["code"], "482913");
    assert_eq!(code["confidence"], "high");

    // A release reaches the relay, and an address off the allowlist is refused.
    let released = ok(call(
        client,
        "release_message",
        json!({ "id": id, "to": ["qa@example.test"] }),
    )
    .await);
    assert_eq!(released["ok"], true);
    assert_eq!(released["to"], json!(["qa@example.test"]));
    let delivered: Page<MessageSummary> = relay
        .client
        .get("/api/inboxes/default/messages")
        .await
        .unwrap();
    assert_eq!(delivered.total, 1);
    let blocked = failed(
        call(
            client,
            "release_message",
            json!({ "id": id, "to": ["x@elsewhere.test"] }),
        )
        .await,
    );
    assert!(blocked.contains("allowlist"), "{blocked}");

    // Failures the agent can act on are tool results that say what to do next.
    let missing = failed(
        call(
            client,
            "get_message",
            json!({ "id": "01JDXK3M8Q2V7T5R9W4Y6Z0ABC" }),
        )
        .await,
    );
    assert!(missing.contains("Call search_messages"), "{missing}");
    let bad_query = failed(call(client, "search_messages", json!({ "query": "form:x" })).await);
    assert!(bad_query.contains("does not parse"), "{bad_query}");
    let timeout = failed(
        call(
            client,
            "wait_for_message",
            json!({ "inbox": "shop", "query": "subject:never", "timeout_seconds": 1 }),
        )
        .await,
    );
    assert!(timeout.contains("since: '2m'"), "{timeout}");

    let deleted = ok(call(
        client,
        "delete_messages",
        json!({ "inbox": "shop", "query": "has:code" }),
    )
    .await);
    assert_eq!(deleted["deleted"], 1);
    let inboxes = ok(call(client, "list_inboxes", json!({})).await);
    assert_eq!(inboxes["inboxes"][0]["total"], 1);
}

async fn call(client: &Client, tool: &'static str, arguments: Value) -> CallToolResult {
    let Value::Object(arguments) = arguments else {
        panic!("arguments are an object");
    };
    client
        .call_tool(CallToolRequestParams::new(tool).with_arguments(arguments))
        .await
        .unwrap()
}

/// The structured result, which the text block repeats.
fn ok(result: CallToolResult) -> Value {
    assert_eq!(result.is_error, Some(false), "{result:?}");
    let structured = result.structured_content.clone().unwrap();
    let text = result.content[0].as_text().unwrap().text.as_str();
    assert_eq!(serde_json::from_str::<Value>(text).unwrap(), structured);
    structured
}

/// The text of a tool error.
fn failed(result: CallToolResult) -> String {
    assert_eq!(result.is_error, Some(true), "{result:?}");
    result.content[0].as_text().unwrap().text.clone()
}

async fn post(live: &Live, inbox: &str, raw: &str) -> MessageSummary {
    live.client
        .post_message(
            &format!("/api/messages?inbox={inbox}"),
            raw.as_bytes().to_vec(),
        )
        .await
        .unwrap()
}
