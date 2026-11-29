//! Links, codes, wait and assert: `GET /api/messages/{id}/links`, `/codes`, `GET /api/wait`
//! and `POST /api/assert`. The waiting itself is in `crate::wait`.

use axum::Json;
use axum::extract::{Path, State};
use jiff::tz::TimeZone;
use mailroom_api::extract::{
    AssertRequest, AssertResult, CodeList, Extract, LinkKind, LinkList, WaitResult,
};
use mailroom_api::{ApiError, ErrorBody, ErrorCode, Id, InboxName};
use mailroom_store::Search;
use serde::Deserialize;
use serde_json::json;
use utoipa::IntoParams;

use super::Ctx;
use super::error::{Failure, JsonBody, QueryArgs};
use crate::wait::{self, SinceArg, WaitError, WaitRequest};

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct LinksQuery {
    /// Only links of this kind.
    kind: Option<LinkKind>,
    /// With `latest` as the id: the newest message of this inbox.
    inbox: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct LatestQuery {
    /// With `latest` as the id: the newest message of this inbox.
    inbox: Option<String>,
}

/// The extracted links of a message, in document order.
#[utoipa::path(
    get,
    path = "/api/messages/{id}/links",
    tag = "messages",
    params(("id" = String, Path, description = "A message id, or `latest`"), LinksQuery),
    responses(
        (status = 200, description = "The links", body = LinkList),
        (status = "default", description = "An error", body = ErrorBody),
    )
)]
pub async fn links(
    State(ctx): State<Ctx>,
    Path(id): Path<String>,
    QueryArgs(query): QueryArgs<LinksQuery>,
) -> Result<Json<LinkList>, Failure> {
    let id = message_id(&ctx, &id, query.inbox.as_deref()).await?;
    let extracted = ctx
        .state
        .store
        .extraction(id)
        .await?
        .ok_or_else(no_message)?;
    let items = extracted
        .links
        .into_iter()
        .filter(|link| query.kind.is_none_or(|kind| link.kind == kind))
        .collect();
    Ok(Json(LinkList { items }))
}

/// The extracted one-time codes of a message, primary first.
#[utoipa::path(
    get,
    path = "/api/messages/{id}/codes",
    tag = "messages",
    params(("id" = String, Path, description = "A message id, or `latest`"), LatestQuery),
    responses(
        (status = 200, description = "The codes", body = CodeList),
        (status = "default", description = "An error", body = ErrorBody),
    )
)]
pub async fn codes(
    State(ctx): State<Ctx>,
    Path(id): Path<String>,
    QueryArgs(query): QueryArgs<LatestQuery>,
) -> Result<Json<CodeList>, Failure> {
    let id = message_id(&ctx, &id, query.inbox.as_deref()).await?;
    let mut items = ctx
        .state
        .store
        .extraction(id)
        .await?
        .ok_or_else(no_message)?
        .codes;
    // Stable, so the rest keep their order of occurrence.
    items.sort_by_key(|code| !code.primary);
    Ok(Json(CodeList { items }))
}

/// A message id from the path, where `latest` is the newest message, in `inbox` when given.
async fn message_id(ctx: &Ctx, raw: &str, inbox: Option<&str>) -> Result<Id, Failure> {
    if !raw.eq_ignore_ascii_case("latest") {
        return raw.parse().map_err(|_| no_message());
    }
    let inbox = inbox.map(|raw| inbox_name(raw, "inbox")).transpose()?;
    let search = Search {
        q: String::new(),
        tz: TimeZone::UTC,
        now: ctx.state.clock.now(),
    };
    let page = ctx
        .state
        .store
        .messages(inbox.as_ref(), &search, None, 1)
        .await?;
    page.items
        .first()
        .map(|newest| newest.id)
        .ok_or_else(no_message)
}

fn no_message() -> Failure {
    Failure::not_found("message", "No such message.")
}

fn inbox_name(raw: &str, field: &'static str) -> Result<InboxName, Failure> {
    InboxName::normalize(raw).ok_or_else(|| {
        Failure::invalid_request(
            "An inbox name needs at least one letter or digit.",
            Some(field),
        )
    })
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct WaitQuery {
    /// The inbox to watch. An unknown name waits for its first mail.
    inbox: String,
    /// A search query.
    q: Option<String>,
    /// For dates in `q`: an IANA zone or an offset. Default `UTC`.
    tz: Option<String>,
    /// `now` (default), `0`, a duration such as `2m`, a message id or an RFC 3339 time.
    #[param(example = "2m")]
    since: Option<String>,
    /// How many matching messages to wait for, 1 to 100. Default 1.
    count: Option<u32>,
    /// `500ms`, `10s`, `2m` or a bare number of seconds. Default `10s`, at most 120 s.
    #[param(example = "10s")]
    timeout: Option<String>,
    /// Only messages with a primary code or primary link count.
    extract: Option<Extract>,
}

/// Holds the request until enough matching messages exist. 408 `wait_timeout` when the
/// timeout runs out.
#[utoipa::path(
    get,
    path = "/api/wait",
    tag = "wait",
    params(WaitQuery),
    responses(
        (status = 200, description = "The matching messages, oldest first", body = WaitResult),
        (status = 408, description = "The timeout ran out", body = ErrorBody),
        (status = "default", description = "An error", body = ErrorBody),
    )
)]
pub async fn wait(
    State(ctx): State<Ctx>,
    QueryArgs(query): QueryArgs<WaitQuery>,
) -> Result<Json<WaitResult>, Failure> {
    let count = query.count.unwrap_or(1);
    if !(1..=wait::MAX_COUNT).contains(&count) {
        return Err(Failure::invalid_request(
            "`count` is 1 to 100.",
            Some("count"),
        ));
    }
    let request = WaitRequest {
        inbox: inbox_name(&query.inbox, "inbox")?,
        q: query.q.unwrap_or_default(),
        tz: wait::time_zone(query.tz.as_deref()).map_err(failure)?,
        since: match query.since.as_deref() {
            Some(since) => SinceArg::parse(since).map_err(failure)?,
            None => SinceArg::Now,
        },
        count,
        timeout: match query.timeout.as_deref() {
            Some(timeout) => wait::limited_duration(timeout, "timeout").map_err(failure)?,
            None => wait::DEFAULT_TIMEOUT,
        },
        extract: query.extract.unwrap_or_default(),
    };
    Ok(Json(
        wait::wait(&ctx.state, request).await.map_err(failure)?,
    ))
}

/// Checks one expectation and always answers 200 with the verdict.
#[utoipa::path(
    post,
    path = "/api/assert",
    tag = "wait",
    request_body = AssertRequest,
    responses(
        (status = 200, description = "The verdict", body = AssertResult),
        (status = "default", description = "An error", body = ErrorBody),
    )
)]
pub async fn assert(
    State(ctx): State<Ctx>,
    JsonBody(body): JsonBody<AssertRequest>,
) -> Result<Json<AssertResult>, Failure> {
    let request = wait::AssertRequest {
        inbox: body.inbox,
        q: body.q.unwrap_or_default(),
        tz: wait::time_zone(body.tz.as_deref()).map_err(failure)?,
        since: match body.since.as_deref() {
            Some(since) => SinceArg::parse(since).map_err(failure)?,
            None => SinceArg::Window(mailroom_store::Since::All),
        },
        within: match body.within.as_deref() {
            Some(within) => wait::limited_duration(within, "within").map_err(failure)?,
            None => std::time::Duration::ZERO,
        },
        expect: body.expect,
    };
    Ok(Json(
        wait::assert(&ctx.state, request).await.map_err(failure)?,
    ))
}

fn failure(error: WaitError) -> Failure {
    match error {
        WaitError::Invalid { field, message } => Failure::invalid_request(message, Some(field)),
        WaitError::Timeout {
            matched,
            count,
            timeout_ms,
        } => Failure(
            ApiError::new(
                ErrorCode::WaitTimeout,
                format!(
                    "{matched} of {count} matching messages arrived within {timeout_ms} ms. \
                     If the mail may have arrived before the wait started, pass since=2m."
                ),
            )
            .with_details(json!({ "matched": matched, "timeout_ms": timeout_ms })),
        ),
        WaitError::Store(error) => error.into(),
    }
}
