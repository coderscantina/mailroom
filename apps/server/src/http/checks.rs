//! The HTML check and the link check: `GET /api/messages/{id}/html-check`, and `GET` and
//! `POST /api/messages/{id}/link-check`. Only the POST sends requests to the message's links;
//! everything else reads the message or the cache.

use axum::Json;
use axum::extract::{Path, State};
use mailroom_api::check::{HtmlCheck, LinkCheckList};
use mailroom_api::{ApiError, ErrorBody, ErrorCode};
use serde::Deserialize;
use utoipa::IntoParams;

use super::Ctx;
use super::error::{Failure, QueryArgs};
use super::messages::resolve;
use crate::hub::Event;

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct CheckArgs {
    /// With the id `latest`: the newest message of this inbox.
    inbox: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct RunArgs {
    /// With the id `latest`: the newest message of this inbox.
    inbox: Option<String>,
    /// Also request verify, reset and magic links. Default false.
    #[serde(default)]
    include_one_time: bool,
}

/// The HTML body against caniemail: a score, the features some clients lack, and a score per
/// client. Computed on the first request and cached. 404 without an HTML body.
#[utoipa::path(
    get,
    path = "/api/messages/{id}/html-check",
    tag = "checks",
    params(("id" = String, Path, description = "A message id, or `latest`"), CheckArgs),
    responses(
        (status = 200, description = "The HTML check", body = HtmlCheck),
        (status = "default", description = "An error", body = ErrorBody),
    )
)]
pub async fn html_check(
    State(ctx): State<Ctx>,
    Path(id): Path<String>,
    QueryArgs(args): QueryArgs<CheckArgs>,
) -> Result<Json<HtmlCheck>, Failure> {
    let id = resolve(&ctx, &id, args.inbox.as_deref()).await?;
    let check = ctx.state.store.html_check(id).await?.ok_or_else(|| {
        Failure::not_found("html", "This message has no HTML part, or does not exist.")
    })?;
    Ok(Json(check))
}

/// The last link check. Sends no request: `items` is empty and `checked_at` null until the
/// check runs.
#[utoipa::path(
    get,
    path = "/api/messages/{id}/link-check",
    tag = "checks",
    params(("id" = String, Path, description = "A message id, or `latest`"), CheckArgs),
    responses(
        (status = 200, description = "The last link check", body = LinkCheckList),
        (status = "default", description = "An error", body = ErrorBody),
    )
)]
pub async fn link_check(
    State(ctx): State<Ctx>,
    Path(id): Path<String>,
    QueryArgs(args): QueryArgs<CheckArgs>,
) -> Result<Json<LinkCheckList>, Failure> {
    let id = resolve(&ctx, &id, args.inbox.as_deref()).await?;
    let list = ctx
        .state
        .store
        .link_check(id)
        .await?
        .ok_or_else(no_message)?;
    Ok(Json(list))
}

/// Runs the link check now: a HEAD request to each distinct http and https link, GET when
/// HEAD fails, redirects followed. 200 links, 8 at a time, 5 s per link, 5 redirects and 30 s
/// in total. Verify, reset and magic links are one-time and some frameworks answer HEAD with
/// their GET handler, so they are returned as skipped unless `include_one_time` is true.
/// Stores the result and sends `message.link_checked`.
#[utoipa::path(
    post,
    path = "/api/messages/{id}/link-check",
    tag = "checks",
    params(("id" = String, Path, description = "A message id, or `latest`"), RunArgs),
    responses(
        (status = 200, description = "The link check", body = LinkCheckList),
        (status = "default", description = "An error", body = ErrorBody),
    )
)]
pub async fn run_link_check(
    State(ctx): State<Ctx>,
    Path(id): Path<String>,
    QueryArgs(args): QueryArgs<RunArgs>,
) -> Result<Json<LinkCheckList>, Failure> {
    let id = resolve(&ctx, &id, args.inbox.as_deref()).await?;
    let store = &ctx.state.store;
    let extracted = store.extraction(id).await?.ok_or_else(no_message)?;
    let checker = &ctx.state.links;
    let targets = checker.select(
        extracted
            .links
            .into_iter()
            .map(|link| (link.url, link.kind)),
        args.include_one_time,
    );
    let items = checker
        .check(targets)
        .await
        .map_err(|error| Failure(ApiError::new(ErrorCode::Internal, error.to_string())))?;
    let checked_at = ctx.state.clock.now();
    store.save_link_check(id, &items, checked_at).await?;
    ctx.state.hub.publish(Event::MessageLinkChecked { id });
    Ok(Json(LinkCheckList {
        items,
        checked_at: Some(checked_at),
    }))
}

fn no_message() -> Failure {
    Failure::not_found("message", "No such message.")
}
