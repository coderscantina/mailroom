//! The message resources: lists and search, one message with its raw bytes, parts and the
//! sandboxed HTML, the read flag, deletes, ingest without SMTP, and deleting an inbox. Every
//! change publishes its live events after the commit.

use axum::Json;
use axum::body::{Body, to_bytes};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use jiff::tz::{Offset, TimeZone};
use mailroom_api::{
    Address, ApiError, Deleted, ErrorBody, ErrorCode, Id, InboxName, MessageDetail, MessageSummary,
    MessagesPatch, Page, Updated,
};
use mailroom_store::{Envelope, InboxChange, IngestedMessage, Search, Select};
use serde::Deserialize;
use serde_json::json;
use utoipa::IntoParams;

use super::Ctx;
use super::error::{Failure, JsonBody, QueryArgs};
use crate::hub::Event;
use crate::ingest::{MAX_EVENT_IDS, publish_deleted};

const DEFAULT_LIMIT: u32 = 50;
const MAX_LIMIT: u32 = 500;
/// The longest `q`, in characters.
const MAX_QUERY_CHARS: usize = 1000;
const MAX_PATCH_IDS: usize = 1000;
const MAX_DELETE_IDS: usize = 100;

/// Scripts never run in served mail. `sandbox` also covers a part or the HTML opened in a
/// tab of its own. The viewer's links may open new tabs, outside the sandbox.
const SANDBOX: &str = "sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src data:";
const VIEWER: &str = "sandbox allow-popups allow-popups-to-escape-sandbox; default-src 'none'; \
     style-src 'unsafe-inline'; img-src data:";

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ListArgs {
    /// A query in the search language. Empty matches every message.
    q: Option<String>,
    /// An IANA zone or a fixed offset like `+01:00`, for dates in `q`. Default `UTC`.
    tz: Option<String>,
    /// 1 to 500, default 50.
    limit: Option<u32>,
    /// The `next_cursor` of the previous page.
    before: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct DeleteArgs {
    /// Comma-separated message ids, at most 100.
    ids: Option<String>,
    /// A search query. Empty with `inbox` clears that inbox.
    q: Option<String>,
    /// Limits `q` to one inbox.
    inbox: Option<String>,
    tz: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct MessageArgs {
    /// With the id `latest`: the newest message of this inbox.
    pub(super) inbox: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct DownloadArgs {
    /// With the id `latest`: the newest message of this inbox.
    inbox: Option<String>,
    /// `1` sends it as a file to save.
    download: Option<u8>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct HtmlArgs {
    /// With the id `latest`: the newest message of this inbox.
    inbox: Option<String>,
    /// `1` lets the viewer load remote images.
    remote: Option<u8>,
}

/// Messages matching `q` across every inbox, newest first.
#[utoipa::path(
    get,
    path = "/api/messages",
    tag = "messages",
    params(ListArgs),
    responses(
        (status = 200, description = "One page of messages", body = Page<MessageSummary>),
        (status = "default", description = "An error", body = ErrorBody),
    )
)]
pub async fn search(
    State(ctx): State<Ctx>,
    QueryArgs(args): QueryArgs<ListArgs>,
) -> Result<Json<Page<MessageSummary>>, Failure> {
    list(&ctx, None, args).await
}

/// The messages of one inbox, as `/api/messages` with `inbox:<inbox>` added to `q`. An
/// unknown inbox is an empty page.
#[utoipa::path(
    get,
    path = "/api/inboxes/{inbox}/messages",
    tag = "messages",
    params(("inbox" = String, Path, description = "The inbox name, normalized"), ListArgs),
    responses(
        (status = 200, description = "One page of messages", body = Page<MessageSummary>),
        (status = "default", description = "An error", body = ErrorBody),
    )
)]
pub async fn inbox_messages(
    State(ctx): State<Ctx>,
    Path(inbox): Path<String>,
    QueryArgs(args): QueryArgs<ListArgs>,
) -> Result<Json<Page<MessageSummary>>, Failure> {
    let inbox = inbox_name(&inbox, "inbox")?;
    list(&ctx, Some(&inbox), args).await
}

async fn list(
    ctx: &Ctx,
    inbox: Option<&InboxName>,
    args: ListArgs,
) -> Result<Json<Page<MessageSummary>>, Failure> {
    let limit = args.limit.unwrap_or(DEFAULT_LIMIT);
    if !(1..=MAX_LIMIT).contains(&limit) {
        return Err(Failure::invalid_request(
            "limit is 1 to 500.",
            Some("limit"),
        ));
    }
    let before = match args.before.as_deref().filter(|before| !before.is_empty()) {
        Some(before) => Some(before.parse::<Id>().map_err(|_| {
            Failure::invalid_request("before is a message id from next_cursor.", Some("before"))
        })?),
        None => None,
    };
    let search = search_of(ctx, args.q, args.tz.as_deref())?;
    let page = ctx
        .state
        .store
        .messages(inbox, &search, before, limit)
        .await?;
    Ok(Json(page))
}

/// Ingests one message without SMTP. It routes like SMTP: an `X-Inbox` header wins, then
/// `?inbox=`, then `default`.
#[utoipa::path(
    post,
    path = "/api/messages",
    tag = "messages",
    params(
        ("inbox" = Option<String>, Query, description = "The inbox, when the message has no X-Inbox header"),
        ("from" = Option<String>, Query, description = "The envelope sender. Default: the From address"),
        ("to" = Option<Vec<String>>, Query, description = "Envelope recipients, repeatable. Default: every To, Cc and Bcc address"),
    ),
    request_body(content = String, content_type = "message/rfc822", description = "The message as sent"),
    responses(
        (status = 201, description = "Stored", body = MessageSummary),
        (status = "default", description = "An error", body = ErrorBody),
    )
)]
pub async fn ingest(
    State(ctx): State<Ctx>,
    QueryArgs(args): QueryArgs<Vec<(String, String)>>,
    headers: HeaderMap,
    body: Body,
) -> Result<(StatusCode, Json<MessageSummary>), Failure> {
    let is_message = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("message/rfc822"));
    if !is_message {
        return Err(Failure::new(
            ErrorCode::UnsupportedMediaType,
            "Send the message as the body with Content-Type: message/rfc822.",
        ));
    }
    let limit = ctx.state.config.max_message_size;
    let raw = to_bytes(body, usize::try_from(limit).unwrap_or(usize::MAX))
        .await
        .map_err(|_| {
            Failure(
                ApiError::new(
                    ErrorCode::PayloadTooLarge,
                    "The message is over the size limit (--max-message-size).",
                )
                .with_details(json!({ "limit": limit })),
            )
        })?
        .to_vec();

    let value = |key: &str| args.iter().find(|(name, _)| name == key).map(|(_, v)| v);
    let inbox = match value("inbox") {
        Some(name) => inbox_name(name, "inbox")?,
        None => InboxName::default_inbox(),
    };
    let to: Vec<String> = args
        .iter()
        .filter(|(name, _)| name == "to")
        .map(|(_, to)| to.clone())
        .collect();
    let headers = mailroom_mail::Mail::parse(&raw).ingest(&[]);
    let address = |address: &Address| address.address.clone();
    let envelope = Envelope {
        mail_from: value("from")
            .cloned()
            .or_else(|| headers.from.as_ref().map(address))
            .unwrap_or_default(),
        rcpt_to: if to.is_empty() {
            [&headers.to, &headers.cc, &headers.bcc]
                .into_iter()
                .flatten()
                .map(address)
                .collect()
        } else {
            to
        },
    };
    let message = IngestedMessage {
        inbox,
        received_at: ctx.state.clock.now(),
        envelope,
        smtp_username: None,
        client_addr: None,
        helo: None,
        raw,
    };
    let committed = crate::ingest::ingest(&ctx.state, message).await?;
    Ok((StatusCode::CREATED, Json(committed.summary)))
}

/// Sets the read flag and adds or removes tags of the messages named by `ids` or matched by
/// `q`. A tag change that would leave a message with more than 32 tags changes nothing.
#[utoipa::path(
    patch,
    path = "/api/messages",
    tag = "messages",
    request_body = MessagesPatch,
    responses(
        (status = 200, description = "How many messages changed", body = Updated),
        (status = "default", description = "An error", body = ErrorBody),
    )
)]
pub async fn patch(
    State(ctx): State<Ctx>,
    JsonBody(patch): JsonBody<MessagesPatch>,
) -> Result<Json<Updated>, Failure> {
    let select = selection(
        &ctx,
        patch.ids.map(|ids| (ids, MAX_PATCH_IDS)),
        patch.q,
        patch.inbox,
        patch.tz.as_deref(),
    )?;
    let add = super::tagging::tag_names(patch.add_tags, "add_tags")?;
    let remove = super::tagging::tag_names(patch.remove_tags, "remove_tags")?;
    let mut changes = Vec::new();
    // Tags go first: a refused tag change leaves the read flag alone too.
    if !add.is_empty() || !remove.is_empty() {
        let tagged = ctx
            .state
            .store
            .set_tags(select.clone(), add, remove)
            .await?;
        for change in &tagged {
            publish_updated(&ctx, change);
        }
        changes.extend(tagged);
    }
    if let Some(read) = patch.read {
        let flagged = ctx.state.store.set_read(select, read).await?;
        for change in &flagged {
            publish_updated(&ctx, change);
            counts(&ctx, change);
        }
        changes.extend(flagged);
    }
    let ids: std::collections::HashSet<Id> = changes
        .iter()
        .flat_map(|change| change.ids.iter().copied())
        .collect();
    Ok(Json(Updated {
        updated: u32::try_from(ids.len()).unwrap_or(u32::MAX),
    }))
}

/// `message.updated` with the ids, or `inbox.changed` for more than [`MAX_EVENT_IDS`].
fn publish_updated(ctx: &Ctx, change: &InboxChange) {
    let inbox = change.inbox.clone();
    let event = match change.ids.len() {
        0 => return,
        1..=MAX_EVENT_IDS => Event::MessageUpdated {
            inbox,
            ids: change.ids.clone(),
        },
        _ => Event::InboxChanged { inbox },
    };
    ctx.state.hub.publish(event);
}

/// Deletes the messages named by `ids` or matched by `q`, permanently.
#[utoipa::path(
    delete,
    path = "/api/messages",
    tag = "messages",
    params(DeleteArgs),
    responses(
        (status = 200, description = "How many messages went", body = Deleted),
        (status = "default", description = "An error", body = ErrorBody),
    )
)]
pub async fn delete_many(
    State(ctx): State<Ctx>,
    QueryArgs(args): QueryArgs<DeleteArgs>,
) -> Result<Json<Deleted>, Failure> {
    let ids = match args.ids {
        Some(ids) => {
            let parsed: Result<Vec<Id>, _> = ids
                .split(',')
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::parse)
                .collect();
            let parsed = parsed.map_err(|_| {
                Failure::invalid_request("ids are comma-separated message ids.", Some("ids"))
            })?;
            Some((parsed, MAX_DELETE_IDS))
        }
        None => None,
    };
    let inbox = match args.inbox.as_deref() {
        Some(name) => Some(inbox_name(name, "inbox")?),
        None => None,
    };
    let select = selection(&ctx, ids, args.q, inbox, args.tz.as_deref())?;
    let changes = ctx.state.store.delete(select).await?;
    for change in &changes {
        publish_deleted(&ctx.state.hub, &change.inbox, &change.ids);
        counts(&ctx, change);
    }
    Ok(Json(Deleted {
        deleted: changed(&changes),
    }))
}

/// One message. `latest` is the newest, of `inbox` when given.
#[utoipa::path(
    get,
    path = "/api/messages/{id}",
    tag = "messages",
    params(("id" = String, Path, description = "A message id, or `latest`"), MessageArgs),
    responses(
        (status = 200, description = "The message", body = MessageDetail),
        (status = "default", description = "An error", body = ErrorBody),
    )
)]
pub async fn detail(
    State(ctx): State<Ctx>,
    Path(id): Path<String>,
    QueryArgs(args): QueryArgs<MessageArgs>,
) -> Result<Json<MessageDetail>, Failure> {
    let id = resolve(&ctx, &id, args.inbox.as_deref()).await?;
    let detail = ctx.state.store.detail(id).await?;
    detail.map(Json).ok_or_else(no_message)
}

/// Deletes one message, permanently.
#[utoipa::path(
    delete,
    path = "/api/messages/{id}",
    tag = "messages",
    params(("id" = String, Path, description = "A message id, or `latest`"), MessageArgs),
    responses(
        (status = 204, description = "Deleted"),
        (status = "default", description = "An error", body = ErrorBody),
    )
)]
pub async fn delete_one(
    State(ctx): State<Ctx>,
    Path(id): Path<String>,
    QueryArgs(args): QueryArgs<MessageArgs>,
) -> Result<StatusCode, Failure> {
    let id = resolve(&ctx, &id, args.inbox.as_deref()).await?;
    let changes = ctx.state.store.delete(Select::Ids(vec![id])).await?;
    if changes.is_empty() {
        return Err(no_message());
    }
    for change in &changes {
        publish_deleted(&ctx.state.hub, &change.inbox, &change.ids);
        counts(&ctx, change);
    }
    Ok(StatusCode::NO_CONTENT)
}

/// The stored bytes, unchanged.
#[utoipa::path(
    get,
    path = "/api/messages/{id}/raw",
    tag = "messages",
    params(("id" = String, Path, description = "A message id, or `latest`"), DownloadArgs),
    responses(
        (status = 200, description = "The message as received", content_type = "message/rfc822"),
        (status = "default", description = "An error", body = ErrorBody),
    )
)]
pub async fn raw(
    State(ctx): State<Ctx>,
    Path(id): Path<String>,
    QueryArgs(args): QueryArgs<DownloadArgs>,
) -> Result<Response, Failure> {
    let id = resolve(&ctx, &id, args.inbox.as_deref()).await?;
    let raw = ctx.state.store.raw(id).await?.ok_or_else(no_message)?;
    let filename = (args.download == Some(1)).then(|| format!("{id}.eml"));
    Ok(served(raw, "message/rfc822", SANDBOX, filename.as_deref()))
}

/// The HTML body for the sandboxed viewer: `cid:` images inlined, links opening in a new
/// tab, scripts never run and remote images only with `remote=1`.
#[utoipa::path(
    get,
    path = "/api/messages/{id}/html",
    tag = "messages",
    params(("id" = String, Path, description = "A message id, or `latest`"), HtmlArgs),
    responses(
        (status = 200, description = "The HTML body", content_type = "text/html"),
        (status = "default", description = "An error, `not_found` without an HTML part", body = ErrorBody),
    )
)]
pub async fn html(
    State(ctx): State<Ctx>,
    Path(id): Path<String>,
    QueryArgs(args): QueryArgs<HtmlArgs>,
) -> Result<Response, Failure> {
    let id = resolve(&ctx, &id, args.inbox.as_deref()).await?;
    let html = ctx.state.store.html(id).await?.ok_or_else(|| {
        Failure::not_found("html", "This message has no HTML part, or does not exist.")
    })?;
    let policy = match args.remote {
        Some(1) => format!("{VIEWER} https: http:"),
        _ => VIEWER.to_owned(),
    };
    let mut response = served(html.into_bytes(), "text/html; charset=utf-8", &policy, None);
    // Remote images must not tell the sender where the mail was opened.
    response.headers_mut().insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    Ok(response)
}

/// One part's decoded body, with the part's own content type.
#[utoipa::path(
    get,
    path = "/api/messages/{id}/parts/{part}",
    tag = "messages",
    params(
        ("id" = String, Path, description = "A message id, or `latest`"),
        ("part" = String, Path, description = "The dotted MIME path, such as `2.1`"),
        DownloadArgs,
    ),
    responses(
        (status = 200, description = "The decoded part"),
        (status = "default", description = "An error", body = ErrorBody),
    )
)]
pub async fn part(
    State(ctx): State<Ctx>,
    Path((id, part)): Path<(String, String)>,
    QueryArgs(args): QueryArgs<DownloadArgs>,
) -> Result<Response, Failure> {
    let id = resolve(&ctx, &id, args.inbox.as_deref()).await?;
    let content = ctx.state.store.part(id, &part).await?.ok_or_else(|| {
        Failure::not_found(
            "part",
            "No such part. The parts tree in the message lists them.",
        )
    })?;
    let content_type = match &content.charset {
        Some(charset) if content.content_type.starts_with("text/") => {
            format!("{}; charset={charset}", content.content_type)
        }
        _ => content.content_type.clone(),
    };
    let filename = (args.download == Some(1)).then(|| {
        content
            .filename
            .clone()
            .unwrap_or_else(|| format!("part-{part}"))
    });
    Ok(served(
        content.bytes,
        &content_type,
        SANDBOX,
        filename.as_deref(),
    ))
}

/// Deletes the inbox, its settings and its mail.
#[utoipa::path(
    delete,
    path = "/api/inboxes/{inbox}",
    tag = "inboxes",
    params(("inbox" = String, Path, description = "The inbox name, normalized")),
    responses(
        (status = 204, description = "Deleted"),
        (status = "default", description = "An error", body = ErrorBody),
    )
)]
pub async fn delete_inbox(
    State(ctx): State<Ctx>,
    Path(inbox): Path<String>,
) -> Result<StatusCode, Failure> {
    let inbox = inbox_name(&inbox, "inbox")?;
    let change = ctx.state.store.delete_inbox(&inbox).await?;
    let change = change.ok_or_else(|| Failure::not_found("inbox", "No such inbox."))?;
    publish_deleted(&ctx.state.hub, &change.inbox, &change.ids);
    ctx.state.hub.publish(Event::InboxDeleted { inbox });
    Ok(StatusCode::NO_CONTENT)
}

/// The id in a path: a message id, or `latest` with an optional inbox.
pub(super) async fn resolve(ctx: &Ctx, id: &str, inbox: Option<&str>) -> Result<Id, Failure> {
    if !id.eq_ignore_ascii_case("latest") {
        return id.parse().map_err(|_| {
            Failure::invalid_request("The id is a message id or latest.", Some("id"))
        });
    }
    let inbox = match inbox {
        Some(name) => Some(inbox_name(name, "inbox")?),
        None => None,
    };
    let latest = ctx.state.store.latest(inbox.as_ref()).await?;
    latest.ok_or_else(no_message)
}

/// `ids` (with their limit) or `q`, never both.
fn selection(
    ctx: &Ctx,
    ids: Option<(Vec<Id>, usize)>,
    q: Option<String>,
    inbox: Option<InboxName>,
    tz: Option<&str>,
) -> Result<Select, Failure> {
    match (ids, q) {
        (Some((ids, max)), None) => {
            if inbox.is_some() {
                return Err(Failure::invalid_request(
                    "inbox only goes with q.",
                    Some("inbox"),
                ));
            }
            if ids.len() > max {
                return Err(Failure::invalid_request(
                    format!("At most {max} ids per request."),
                    Some("ids"),
                ));
            }
            Ok(Select::Ids(ids))
        }
        (None, Some(q)) => Ok(Select::Search {
            search: search_of(ctx, Some(q), tz)?,
            inbox,
        }),
        _ => Err(Failure::invalid_request(
            "Send exactly one of ids and q.",
            Some("ids"),
        )),
    }
}

fn search_of(ctx: &Ctx, q: Option<String>, tz: Option<&str>) -> Result<Search, Failure> {
    let q = q.unwrap_or_default();
    if q.chars().count() > MAX_QUERY_CHARS {
        return Err(Failure::invalid_request(
            "q is at most 1,000 characters.",
            Some("q"),
        ));
    }
    Ok(Search {
        q,
        tz: zone(tz)?,
        now: ctx.state.clock.now(),
    })
}

/// An IANA zone such as `Europe/Vienna`, or a fixed offset such as `+01:00`. Default UTC.
fn zone(tz: Option<&str>) -> Result<TimeZone, Failure> {
    let invalid =
        || Failure::invalid_request("tz is an IANA zone or an offset like +01:00.", Some("tz"));
    let Some(tz) = tz.map(str::trim).filter(|tz| !tz.is_empty()) else {
        return Ok(TimeZone::UTC);
    };
    let Some(sign) = tz
        .strip_prefix('+')
        .map(|_| 1)
        .or(tz.strip_prefix('-').map(|_| -1))
    else {
        return TimeZone::get(tz).map_err(|_| invalid());
    };
    let (hours, minutes) = tz[1..].split_once(':').ok_or_else(invalid)?;
    let hours: i32 = hours.parse().map_err(|_| invalid())?;
    let minutes: i32 = minutes.parse().map_err(|_| invalid())?;
    if !(0..=23).contains(&hours) || !(0..=59).contains(&minutes) {
        return Err(invalid());
    }
    let offset =
        Offset::from_seconds(sign * (hours * 3600 + minutes * 60)).map_err(|_| invalid())?;
    Ok(TimeZone::fixed(offset))
}

pub(super) fn inbox_name(name: &str, field: &str) -> Result<InboxName, Failure> {
    InboxName::normalize(name).ok_or_else(|| {
        Failure::invalid_request("The inbox name is empty after normalizing.", Some(field))
    })
}

fn no_message() -> Failure {
    Failure::not_found("message", "No such message.")
}

fn changed(changes: &[InboxChange]) -> u32 {
    let count: usize = changes.iter().map(|change| change.ids.len()).sum();
    u32::try_from(count).unwrap_or(u32::MAX)
}

fn counts(ctx: &Ctx, change: &InboxChange) {
    let state = &ctx.state;
    state
        .counts
        .changed(&state.hub, &change.inbox, change.total, change.unread);
}

/// Stored mail served to a browser: never sniffed, always under `policy`, and saved as a
/// file when it has a file name.
fn served(bytes: Vec<u8>, content_type: &str, policy: &str, filename: Option<&str>) -> Response {
    let content_type = HeaderValue::from_str(content_type)
        .unwrap_or(HeaderValue::from_static("application/octet-stream"));
    let mut response = (StatusCode::OK, bytes).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, content_type);
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    if let Ok(policy) = HeaderValue::from_str(policy) {
        headers.insert(HeaderName::from_static("content-security-policy"), policy);
    }
    if let Some(filename) = filename
        && let Ok(value) = HeaderValue::from_str(&attachment(filename))
    {
        headers.insert(header::CONTENT_DISPOSITION, value);
    }
    response
}

/// `attachment` with an ASCII `filename` and the exact name as RFC 5987 `filename*`.
fn attachment(filename: &str) -> String {
    let ascii: String = filename
        .chars()
        .map(|c| match c {
            ' '..='~' if c != '"' && c != '\\' => c,
            _ => '_',
        })
        .collect();
    let encoded: String = filename
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-' | b'_' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect();
    format!("attachment; filename=\"{ascii}\"; filename*=UTF-8''{encoded}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zones_take_names_and_offsets() {
        assert!(zone(None).is_ok());
        assert!(zone(Some("Europe/Vienna")).is_ok());
        let offset = zone(Some("+01:30")).unwrap();
        assert_eq!(offset.to_fixed_offset().unwrap().seconds(), 5400);
        assert!(zone(Some("-05:00")).is_ok());
        assert!(zone(Some("Mars/Base")).is_err());
        assert!(zone(Some("+1")).is_err());
    }

    #[test]
    fn download_names_keep_unicode_in_the_extended_form() {
        assert_eq!(
            attachment("Rechnung März.pdf"),
            "attachment; filename=\"Rechnung M_rz.pdf\"; filename*=UTF-8''Rechnung%20M%C3%A4rz.pdf"
        );
    }
}
