//! MCP at `/mcp` over streamable HTTP (decision 0006). The tools are the ones in the API
//! contract's "MCP tools" and call the same store reads, wait and deletes as REST. The
//! access guard in front of the router checks the token, `Host` and `Origin`, so the
//! transport's own host check is off. Stateless, with plain JSON answers, so `mailroom mcp`
//! can relay each message as one POST.

mod text;

use std::sync::Arc;
use std::time::Duration;

use mailroom_api::extract::{Code, Confidence, Extract, Link, LinkKind};
use mailroom_api::{Address, Id, InboxName, MessageDetail, MessageSummary, ReleaseRequest};
use mailroom_store::{Search, Select, StoreError};
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::{Json, Parameters};
use rmcp::schemars::{self, JsonSchema};
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ServerHandler, tool, tool_handler, tool_router};
use serde::{Deserialize, Serialize};

use crate::ingest::publish_deleted;
use crate::relay::{self, ReleaseError};
use crate::state::State;
use crate::wait::{self, SinceArg, WaitError, WaitRequest};

/// Characters per body by default and at most.
const DEFAULT_MAX_CHARS: u32 = 16_000;
const MAX_MAX_CHARS: u32 = 100_000;
const DEFAULT_SEARCH_LIMIT: u32 = 10;
const MAX_SEARCH_LIMIT: u32 = 50;
const DEFAULT_WAIT_SECONDS: u32 = 30;
const MAX_LINKS: usize = 100;
/// Links in `get_message`; `get_links` has the rest.
const MESSAGE_LINKS: usize = 20;
const MAX_HEADERS: usize = 100;
const MAX_HEADER_CHARS: usize = 1000;
const MAX_QUERY_CHARS: usize = 1000;

/// The `/mcp` service for the router.
pub fn service(state: Arc<State>) -> StreamableHttpService<Mailroom, LocalSessionManager> {
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_sse_keep_alive(None)
        .disable_allowed_hosts();
    StreamableHttpService::new(
        move || Ok(Mailroom::new(Arc::clone(&state))),
        Arc::default(),
        config,
    )
}

/// The MCP server of one Mailroom. One per request, cheap to make.
#[derive(Clone)]
pub struct Mailroom {
    state: Arc<State>,
    tool_router: ToolRouter<Self>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct InboxesOut {
    inboxes: Vec<InboxOut>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct InboxOut {
    name: String,
    total: u32,
    unread: u32,
    /// When the newest email arrived, null for an empty inbox.
    latest_at: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SearchParams {
    /// Gmail-like search, such as `from:shop subject:reset has:code`. Empty matches every email.
    query: String,
    /// Only emails in this inbox.
    inbox: Option<String>,
    /// How many emails to return, newest first: 1 to 50, default 10.
    limit: Option<u32>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct SearchOut {
    messages: Vec<AgentSummary>,
    /// Every email that matches, also those past `limit`.
    total: u32,
}

/// One email in a list.
#[derive(Debug, Serialize, JsonSchema)]
pub struct AgentSummary {
    id: String,
    inbox: String,
    received_at: String,
    /// `Name <address>`.
    from: Option<String>,
    to: Vec<String>,
    subject: String,
    snippet: String,
    tags: Vec<String>,
    /// The one-time code, when the email has one.
    primary_code: Option<String>,
    /// The verify, reset or magic login link, when the email has one.
    primary_link: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Include {
    Text,
    Html,
    Headers,
    Raw,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetMessageParams {
    /// An email id, or `latest` for the newest one.
    id: String,
    /// With `latest`: the newest email of this inbox.
    inbox: Option<String>,
    /// The parts to return: `text`, `html`, `headers`, `raw`. Default `["text"]`.
    include: Option<Vec<Include>>,
    /// The most characters per body: default 16000, at most 100000.
    max_chars: Option<u32>,
}

/// One email with the bodies asked for.
#[derive(Debug, Serialize, JsonSchema)]
pub struct AgentMessage {
    #[serde(flatten)]
    summary: AgentSummary,
    cc: Vec<String>,
    reply_to: Vec<String>,
    attachments: Vec<AgentAttachment>,
    /// The first 20 links. `get_links` lists them all.
    links: Vec<AgentLink>,
    codes: Vec<AgentCode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    /// `plain` for the text body, `html` when the text was made from the HTML body.
    #[serde(skip_serializing_if = "Option::is_none")]
    text_source: Option<TextSource>,
    #[serde(skip_serializing_if = "Option::is_none")]
    html: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    headers: Option<Vec<AgentHeader>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    raw: Option<String>,
    /// The bodies that were cut at `max_chars`.
    truncated: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TextSource {
    Plain,
    Html,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct AgentAttachment {
    /// The MIME part, for `/api/messages/{id}/parts/{part}`.
    part: String,
    filename: Option<String>,
    content_type: String,
    size: u32,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct AgentHeader {
    name: String,
    value: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct WaitParams {
    /// The inbox to watch. An unknown name waits for its first email.
    inbox: String,
    /// Only emails matching this search.
    query: Option<String>,
    /// Which emails count: `now` (default), a duration like `2m`, `0` for every stored
    /// email, a message id, or an RFC 3339 time.
    since: Option<String>,
    /// How long to wait: default 30, at most 120.
    timeout_seconds: Option<u32>,
    /// Only count an email that has a one-time code or a main link.
    extract: Option<ExtractKind>,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExtractKind {
    Code,
    Link,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct WaitOut {
    message: AgentSummary,
    /// The one-time code of the email, when it has one.
    code: Option<String>,
    /// Its main link, when it has one.
    link: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LinksParams {
    /// An email id, or `latest` for the newest one.
    id: String,
    /// With `latest`: the newest email of this inbox.
    inbox: Option<String>,
    /// Only links of this kind.
    kind: Option<Kind>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Verify,
    Reset,
    Magic,
    Unsubscribe,
    Other,
}

impl From<LinkKind> for Kind {
    fn from(kind: LinkKind) -> Self {
        match kind {
            LinkKind::Verify => Self::Verify,
            LinkKind::Reset => Self::Reset,
            LinkKind::Magic => Self::Magic,
            LinkKind::Unsubscribe => Self::Unsubscribe,
            LinkKind::Other => Self::Other,
        }
    }
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct LinksOut {
    links: Vec<AgentLink>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct AgentLink {
    url: String,
    /// The anchor text, empty for links from plain text.
    text: String,
    kind: Kind,
    /// The link a user would click to finish the flow.
    primary: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct MessageParams {
    /// An email id, or `latest` for the newest one.
    id: String,
    /// With `latest`: the newest email of this inbox.
    inbox: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct CodeOut {
    /// The best candidate, null when the email has none.
    code: Option<String>,
    confidence: Option<Level>,
    /// Every candidate, best first.
    codes: Vec<AgentCode>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct AgentCode {
    value: String,
    confidence: Level,
}

#[derive(Debug, Clone, Copy, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    High,
    Low,
}

impl From<Confidence> for Level {
    fn from(confidence: Confidence) -> Self {
        match confidence {
            Confidence::High => Self::High,
            Confidence::Low => Self::Low,
        }
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DeleteParams {
    /// The inbox to delete from.
    inbox: String,
    /// Only the emails matching this search. Without it, every email in the inbox.
    query: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct DeletedOut {
    deleted: u32,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReleaseParams {
    /// An email id, or `latest` for the newest one.
    id: String,
    /// Recipients to send it to. Default: the original recipients.
    to: Option<Vec<String>>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ReleaseOut {
    ok: bool,
    /// Who the relay was asked to deliver to.
    to: Vec<String>,
    /// The relay's last SMTP reply.
    reply: String,
}

/// Every tool answers `Result<Json<T>, String>`, written out so the macro sees the output
/// schema. The `String` is a failure the agent can act on, sent with `isError`.
#[tool_router]
impl Mailroom {
    /// `release_message` is listed only when the relay is configured.
    pub fn new(state: Arc<State>) -> Self {
        let mut tool_router = Self::tool_router();
        if state.relay.is_none() {
            tool_router.remove_route("release_message");
        }
        Self { state, tool_router }
    }

    #[tool(
        description = "List the inboxes in this Mailroom with their message and unread counts. Each app picks its inbox with its SMTP username; mail sent without one lands in 'default'.",
        annotations(read_only_hint = true)
    )]
    async fn list_inboxes(&self) -> Result<Json<InboxesOut>, String> {
        let inboxes = self.state.store.inboxes().await.map_err(store_error)?;
        Ok(Json(InboxesOut {
            inboxes: inboxes
                .into_iter()
                .map(|inbox| InboxOut {
                    name: inbox.name.to_string(),
                    total: inbox.total,
                    unread: inbox.unread,
                    latest_at: inbox.latest_at.map(|at| at.to_string()),
                })
                .collect(),
        }))
    }

    #[tool(
        description = "Find captured emails. query uses Gmail-like syntax: free words, \"exact phrases\", from:, to:, subject:, tag:, has:code, has:link, has:attachment, is:unread, after:10m, before:2026-11-28, larger:500k, -term to exclude, OR between terms. Returns newest first, with the primary code and link of each message when it has one.",
        annotations(read_only_hint = true)
    )]
    async fn search_messages(
        &self,
        Parameters(params): Parameters<SearchParams>,
    ) -> Result<Json<SearchOut>, String> {
        let limit = params.limit.unwrap_or(DEFAULT_SEARCH_LIMIT);
        if !(1..=MAX_SEARCH_LIMIT).contains(&limit) {
            return Err(format!("limit is 1 to {MAX_SEARCH_LIMIT}."));
        }
        let inbox = params.inbox.as_deref().map(inbox_name).transpose()?;
        let search = self.search(params.query)?;
        let store = &self.state.store;
        let page = store
            .messages(inbox.as_ref(), &search, None, limit)
            .await
            .map_err(store_error)?;
        let mut messages = Vec::with_capacity(page.items.len());
        for summary in page.items {
            let primary = self.primary(&summary).await?;
            messages.push(agent_summary(summary, primary));
        }
        Ok(Json(SearchOut {
            messages,
            total: page.total,
        }))
    }

    #[tool(
        description = "Read one email by id, or the newest one with id 'latest' and an optional inbox. Returns the plain text body by default; HTML-only mail is converted to text. Ask for 'html', 'headers' or 'raw' only when you need them, since they are long. Bodies over max_chars are cut and end with a truncation note.",
        annotations(read_only_hint = true)
    )]
    async fn get_message(
        &self,
        Parameters(params): Parameters<GetMessageParams>,
    ) -> Result<Json<AgentMessage>, String> {
        let max_chars = params.max_chars.unwrap_or(DEFAULT_MAX_CHARS);
        if !(1..=MAX_MAX_CHARS).contains(&max_chars) {
            return Err(format!("max_chars is 1 to {MAX_MAX_CHARS}."));
        }
        let max_chars = max_chars as usize;
        let include = params.include.unwrap_or_else(|| vec![Include::Text]);
        let id = self.resolve(&params.id, params.inbox.as_deref()).await?;
        let detail = self
            .state
            .store
            .detail(id)
            .await
            .map_err(store_error)?
            .ok_or_else(|| no_message(&params.id))?;
        let raw = match include.contains(&Include::Raw) {
            true => self.state.store.raw(id).await.map_err(store_error)?,
            false => None,
        };
        Ok(Json(agent_message(detail, raw, &include, max_chars)))
    }

    #[tool(
        description = "Wait until an email matching query arrives in inbox and return it, with its one-time code and main link (verify, reset or magic login) when present. By default only mail that arrives after this call counts. If you already triggered the email, pass since: '2m' to include mail from the last two minutes. Set extract to 'code' or 'link' to wait only for a message that has one. Fails after timeout_seconds.",
        annotations(read_only_hint = true)
    )]
    async fn wait_for_message(
        &self,
        Parameters(params): Parameters<WaitParams>,
    ) -> Result<Json<WaitOut>, String> {
        let seconds = params.timeout_seconds.unwrap_or(DEFAULT_WAIT_SECONDS);
        let timeout = Duration::from_secs(u64::from(seconds));
        if timeout > wait::MAX_WAIT {
            return Err("timeout_seconds is at most 120.".to_owned());
        }
        let inbox = inbox_name(&params.inbox)?;
        let q = params.query.unwrap_or_default();
        check_query(&q)?;
        let request = WaitRequest {
            inbox: inbox.clone(),
            q: q.clone(),
            tz: jiff::tz::TimeZone::UTC,
            since: match params.since.as_deref() {
                Some(since) => SinceArg::parse(since).map_err(wait_error)?,
                None => SinceArg::Now,
            },
            count: 1,
            timeout,
            extract: match params.extract {
                None => Extract::None,
                Some(ExtractKind::Code) => Extract::Code,
                Some(ExtractKind::Link) => Extract::Link,
            },
        };
        let result = match wait::wait(&self.state, request).await {
            Ok(result) => result,
            Err(WaitError::Timeout { .. }) => {
                let matching = match q.trim() {
                    "" => String::new(),
                    q => format!(" matching \"{q}\""),
                };
                return Err(format!(
                    "No email{matching} arrived in inbox \"{inbox}\" within {seconds}s. \
                     If the app sent it before this call, call again with since: '2m'. \
                     Otherwise check that the app sends with SMTP username \"{inbox}\" \
                     and call again."
                ));
            }
            Err(error) => return Err(wait_error(error)),
        };
        let message = result
            .messages
            .into_iter()
            .last()
            .ok_or_else(|| "The wait returned no email.".to_owned())?;
        let primary = (result.code.clone(), result.link.clone());
        Ok(Json(WaitOut {
            message: agent_summary(message, primary),
            code: result.code,
            link: result.link,
        }))
    }

    #[tool(
        description = "List the links in an email in document order, each with its anchor text and a kind: verify, reset, magic, unsubscribe or other. The primary link is the one a user would click to finish the flow.",
        annotations(read_only_hint = true)
    )]
    async fn get_links(
        &self,
        Parameters(params): Parameters<LinksParams>,
    ) -> Result<Json<LinksOut>, String> {
        let id = self.resolve(&params.id, params.inbox.as_deref()).await?;
        let extracted = self
            .state
            .store
            .extraction(id)
            .await
            .map_err(store_error)?
            .ok_or_else(|| no_message(&params.id))?;
        let links = extracted
            .links
            .into_iter()
            .filter(|link| params.kind.is_none_or(|kind| Kind::from(link.kind) == kind))
            .take(MAX_LINKS)
            .map(agent_link)
            .collect();
        Ok(Json(LinksOut { links }))
    }

    #[tool(
        description = "Get the one-time code (OTP, PIN, verification code) from an email. code is the best candidate; codes lists every candidate with its confidence. code is null when the email has none.",
        annotations(read_only_hint = true)
    )]
    async fn get_code(
        &self,
        Parameters(params): Parameters<MessageParams>,
    ) -> Result<Json<CodeOut>, String> {
        let id = self.resolve(&params.id, params.inbox.as_deref()).await?;
        let extracted = self
            .state
            .store
            .extraction(id)
            .await
            .map_err(store_error)?
            .ok_or_else(|| no_message(&params.id))?;
        let mut codes = extracted.codes;
        codes.sort_by_key(|code| !code.primary);
        let primary = codes.iter().find(|code| code.primary);
        Ok(Json(CodeOut {
            code: primary.map(|code| code.value.clone()),
            confidence: primary.map(|code| code.confidence.into()),
            codes: codes.into_iter().map(agent_code).collect(),
        }))
    }

    #[tool(
        description = "Delete emails in one inbox. With a query, only the matching ones; without, every email in the inbox. Deleting is permanent. Use it to start a test from an empty inbox.",
        annotations(destructive_hint = true, idempotent_hint = true)
    )]
    async fn delete_messages(
        &self,
        Parameters(params): Parameters<DeleteParams>,
    ) -> Result<Json<DeletedOut>, String> {
        let inbox = inbox_name(&params.inbox)?;
        let search = self.search(params.query.unwrap_or_default())?;
        let state = &self.state;
        let changes = state
            .store
            .delete(Select::Search {
                search,
                inbox: Some(inbox),
            })
            .await
            .map_err(store_error)?;
        let mut deleted = 0;
        for change in &changes {
            publish_deleted(&state.hub, &change.inbox, &change.ids);
            state
                .counts
                .changed(&state.hub, &change.inbox, change.total, change.unread);
            deleted += change.ids.len();
        }
        Ok(Json(DeletedOut {
            deleted: u32::try_from(deleted).unwrap_or(u32::MAX),
        }))
    }

    #[tool(
        description = "Send a captured email on to a real mailbox through the configured SMTP relay. Only do this when the user asked for it: the mail leaves this machine. Recipients default to the original ones.",
        annotations(open_world_hint = true)
    )]
    async fn release_message(
        &self,
        Parameters(params): Parameters<ReleaseParams>,
    ) -> Result<Json<ReleaseOut>, String> {
        let id = self.resolve(&params.id, None).await?;
        let request = ReleaseRequest {
            to: params.to,
            ..ReleaseRequest::default()
        };
        let release = relay::release(&self.state, id, request)
            .await
            .map_err(release_error)?;
        if !release.ok {
            return Err(format!(
                "The relay did not take the email: {}",
                release.reply
            ));
        }
        Ok(Json(ReleaseOut {
            ok: release.ok,
            to: release.to,
            reply: release.reply,
        }))
    }
}

#[tool_handler(
    router = self.tool_router,
    name = "mailroom",
    instructions = "Mailroom captures the email that apps on this machine send. Use wait_for_message after triggering a sign-up, sign-in or password reset to get the code or link, search_messages and get_message to read mail, and delete_messages to start a test from an empty inbox."
)]
impl ServerHandler for Mailroom {}

impl Mailroom {
    fn search(&self, q: String) -> Result<Search, String> {
        check_query(&q)?;
        Ok(Search {
            q,
            tz: jiff::tz::TimeZone::UTC,
            now: self.state.clock.now(),
        })
    }

    /// A message id, or `latest` in `inbox` when given.
    async fn resolve(&self, raw: &str, inbox: Option<&str>) -> Result<Id, String> {
        if !raw.trim().eq_ignore_ascii_case("latest") {
            return raw.trim().parse().map_err(|_| {
                format!(
                    "\"{raw}\" is not an email id. Pass an id from search_messages or 'latest'."
                )
            });
        }
        let inbox = inbox.map(inbox_name).transpose()?;
        let latest = self
            .state
            .store
            .latest(inbox.as_ref())
            .await
            .map_err(store_error)?;
        latest.ok_or_else(|| match inbox {
            Some(inbox) => format!(
                "Inbox \"{inbox}\" has no email. Call list_inboxes to see the inboxes, or wait_for_message to wait for one."
            ),
            None => "No email has arrived yet. Call wait_for_message to wait for one.".to_owned(),
        })
    }

    /// The primary code and link of a listed message, read only when it has any.
    async fn primary(
        &self,
        summary: &MessageSummary,
    ) -> Result<(Option<String>, Option<String>), String> {
        if summary.code_count == 0 && summary.link_count == 0 {
            return Ok((None, None));
        }
        let extracted = self
            .state
            .store
            .extraction(summary.id)
            .await
            .map_err(store_error)?;
        let Some(extracted) = extracted else {
            return Ok((None, None));
        };
        Ok(primaries(&extracted.codes, &extracted.links))
    }
}

fn primaries(codes: &[Code], links: &[Link]) -> (Option<String>, Option<String>) {
    let code = codes.iter().find(|code| code.primary);
    let link = links.iter().find(|link| link.primary);
    (
        code.map(|code| code.value.clone()),
        link.map(|link| link.url.clone()),
    )
}

fn agent_message(
    detail: MessageDetail,
    raw: Option<Vec<u8>>,
    include: &[Include],
    max_chars: usize,
) -> AgentMessage {
    let id = detail.summary.id;
    let mut truncated = Vec::new();
    let mut capped = |name: &str, body: String| match text::cap(&body, max_chars, id) {
        Some(cut) => {
            truncated.push(name.to_owned());
            cut
        }
        None => body,
    };
    let (text, text_source) = match include.contains(&Include::Text) {
        false => (None, None),
        true => match (&detail.text, &detail.html) {
            (Some(text), _) => (
                Some(capped("text", text.replace("\r\n", "\n"))),
                Some(TextSource::Plain),
            ),
            (None, Some(html)) => (
                Some(capped("text", text::html_to_text(html))),
                Some(TextSource::Html),
            ),
            (None, None) => (Some(String::new()), Some(TextSource::Plain)),
        },
    };
    let html = match include.contains(&Include::Html) {
        true => detail.html.clone().map(|html| capped("html", html)),
        false => None,
    };
    let raw = raw.map(|raw| capped("raw", String::from_utf8_lossy(&raw).into_owned()));
    let headers = include.contains(&Include::Headers).then(|| {
        let mut cut_any = detail.headers.len() > MAX_HEADERS;
        let headers = detail
            .headers
            .iter()
            .take(MAX_HEADERS)
            .map(|header| AgentHeader {
                name: header.name.clone(),
                value: match text::cut(&header.value, MAX_HEADER_CHARS) {
                    Some(cut) => {
                        cut_any = true;
                        cut
                    }
                    None => header.value.clone(),
                },
            })
            .collect::<Vec<_>>();
        if cut_any {
            truncated.push("headers".to_owned());
        }
        headers
    });
    let primary = primaries(&detail.codes, &detail.links);
    let mut codes = detail.codes;
    codes.sort_by_key(|code| !code.primary);
    AgentMessage {
        cc: addresses(&detail.summary.cc),
        reply_to: addresses(&detail.summary.reply_to),
        summary: agent_summary(detail.summary, primary),
        attachments: detail
            .attachments
            .into_iter()
            .map(|attachment| AgentAttachment {
                part: attachment.part,
                filename: attachment.filename,
                content_type: attachment.content_type,
                size: attachment.size,
            })
            .collect(),
        links: detail
            .links
            .into_iter()
            .take(MESSAGE_LINKS)
            .map(agent_link)
            .collect(),
        codes: codes.into_iter().map(agent_code).collect(),
        text,
        text_source,
        html,
        headers,
        raw,
        truncated,
    }
}

fn agent_summary(
    summary: MessageSummary,
    (primary_code, primary_link): (Option<String>, Option<String>),
) -> AgentSummary {
    AgentSummary {
        id: summary.id.to_string(),
        inbox: summary.inbox.to_string(),
        received_at: summary.received_at.to_string(),
        from: summary.from.as_ref().map(address),
        to: addresses(&summary.to),
        subject: summary.subject,
        snippet: summary.snippet,
        tags: summary.tags,
        primary_code,
        primary_link,
    }
}

fn agent_link(link: Link) -> AgentLink {
    AgentLink {
        url: link.url,
        text: link.text,
        kind: link.kind.into(),
        primary: link.primary,
    }
}

fn agent_code(code: Code) -> AgentCode {
    AgentCode {
        value: code.value,
        confidence: code.confidence.into(),
    }
}

/// `Name <address>`, or the bare address without a name.
fn address(address: &Address) -> String {
    match address.name.as_deref().filter(|name| !name.is_empty()) {
        Some(name) => format!("{name} <{}>", address.address),
        None => address.address.clone(),
    }
}

fn addresses(list: &[Address]) -> Vec<String> {
    list.iter().map(address).collect()
}

fn inbox_name(raw: &str) -> Result<InboxName, String> {
    InboxName::normalize(raw).ok_or_else(|| {
        format!("\"{raw}\" is not an inbox name: it needs a letter or digit. Call list_inboxes to see them.")
    })
}

fn check_query(q: &str) -> Result<(), String> {
    match q.chars().count() > MAX_QUERY_CHARS {
        true => Err(format!("query is at most {MAX_QUERY_CHARS} characters.")),
        false => Ok(()),
    }
}

fn no_message(raw: &str) -> String {
    format!(
        "No email with id \"{raw}\". It may have been deleted. Call search_messages to find one."
    )
}

fn store_error(error: StoreError) -> String {
    match error {
        StoreError::InvalidQuery {
            message,
            position,
            expected,
            ..
        } => format!(
            "The query does not parse at character {position}: {message} Expected {expected}."
        ),
        error => format!("Mailroom could not read its store: {error}"),
    }
}

fn wait_error(error: WaitError) -> String {
    match error {
        WaitError::Invalid { message, .. } => message,
        WaitError::Timeout { .. } => "The wait ran out of time.".to_owned(),
        WaitError::Store(error) => store_error(error),
    }
}

fn release_error(error: ReleaseError) -> String {
    match error {
        ReleaseError::NotConfigured => {
            "No relay is configured. Add a [relay] table to config.toml and restart.".to_owned()
        }
        ReleaseError::NotFound => {
            "No such email. It may have been deleted. Call search_messages to find one.".to_owned()
        }
        ReleaseError::Invalid { message, .. } => message,
        ReleaseError::Blocked(recipients) => format!(
            "Not on the relay's allowlist: {}. Nothing was sent. Release to another recipient, or ask the user to extend allowed_recipients in config.toml.",
            recipients.join(", ")
        ),
        ReleaseError::Store(error) => store_error(error),
    }
}
