//! Tags, tag rules and release: `GET /api/tags`, the rules of an inbox, and
//! `POST /api/messages/{id}/release`.

use axum::Json;
use axum::extract::{Path, State};
use mailroom_api::{
    ApiError, ErrorBody, ErrorCode, Release, ReleaseRequest, Rule, RuleList, TagList,
};
use mailroom_mail::{MAX_TAGS, normalize_tags};
use serde::Deserialize;
use serde_json::json;
use utoipa::IntoParams;

use super::Ctx;
use super::error::{Failure, JsonBody, QueryArgs};
use super::messages::{MessageArgs, inbox_name, resolve};
use crate::hub::Event;
use crate::relay::{self, ReleaseError};

/// Tag rules one inbox may have (api.md, Limits).
const MAX_RULES: usize = 50;

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct TagArgs {
    /// Only tags of this inbox's mail.
    inbox: Option<String>,
}

/// Tag names from a request: at most 32, normalized, empty names dropped.
pub(super) fn tag_names(
    names: Option<Vec<String>>,
    field: &'static str,
) -> Result<Vec<String>, Failure> {
    let names = names.unwrap_or_default();
    if names.len() > MAX_TAGS {
        return Err(Failure::invalid_request(
            format!("{field} takes at most {MAX_TAGS} tags."),
            Some(field),
        ));
    }
    Ok(normalize_tags(&names))
}

/// Tags with how many messages carry them, sorted by name.
#[utoipa::path(
    get,
    path = "/api/tags",
    tag = "messages",
    params(TagArgs),
    responses(
        (status = 200, description = "The tags", body = TagList),
        (status = "default", description = "An error", body = ErrorBody),
    )
)]
pub async fn tags(
    State(ctx): State<Ctx>,
    QueryArgs(args): QueryArgs<TagArgs>,
) -> Result<Json<TagList>, Failure> {
    let inbox = match args.inbox.as_deref() {
        Some(name) => Some(inbox_name(name, "inbox")?),
        None => None,
    };
    let items = ctx.state.store.tags(inbox.as_ref()).await?;
    Ok(Json(TagList { items }))
}

/// The inbox's tag rules in the order they run.
#[utoipa::path(
    get,
    path = "/api/inboxes/{inbox}/rules",
    tag = "inboxes",
    params(("inbox" = String, Path, description = "The inbox name, normalized")),
    responses(
        (status = 200, description = "The rules", body = RuleList),
        (status = "default", description = "An error, `not_found` for an unknown inbox", body = ErrorBody),
    )
)]
pub async fn rules(
    State(ctx): State<Ctx>,
    Path(inbox): Path<String>,
) -> Result<Json<RuleList>, Failure> {
    let inbox = inbox_name(&inbox, "inbox")?;
    let items = ctx.state.store.rules(&inbox).await?;
    let items = items.ok_or_else(|| Failure::not_found("inbox", "No such inbox."))?;
    Ok(Json(RuleList { items }))
}

/// Replaces the inbox's tag rules, creating the inbox as a first mail would. Rules apply to
/// the next message and never retag stored mail. A rule with a bad query fails with
/// `invalid_query` and `details.rule`, its index.
#[utoipa::path(
    put,
    path = "/api/inboxes/{inbox}/rules",
    tag = "inboxes",
    params(("inbox" = String, Path, description = "The inbox name, normalized")),
    request_body = RuleList,
    responses(
        (status = 200, description = "The rules as stored, tags normalized", body = RuleList),
        (status = "default", description = "An error", body = ErrorBody),
    )
)]
pub async fn put_rules(
    State(ctx): State<Ctx>,
    Path(inbox): Path<String>,
    JsonBody(list): JsonBody<RuleList>,
) -> Result<Json<RuleList>, Failure> {
    let inbox = inbox_name(&inbox, "inbox")?;
    if list.items.len() > MAX_RULES {
        return Err(Failure::invalid_request(
            format!("An inbox has at most {MAX_RULES} rules."),
            Some("items"),
        ));
    }
    let mut rules = Vec::with_capacity(list.items.len());
    for (index, rule) in list.items.into_iter().enumerate() {
        let q = rule.q.trim().to_owned();
        if let Err(error) = mailroom_mail::search::parse(&q) {
            return Err(Failure(
                ApiError::new(ErrorCode::InvalidQuery, error.message).with_details(json!({
                    "rule": index,
                    "position": error.position,
                    "length": error.length,
                    "expected": error.expected,
                })),
            ));
        }
        let tags = tag_names(Some(rule.tags), "tags")?;
        if tags.is_empty() {
            return Err(Failure(
                ApiError::new(
                    ErrorCode::InvalidRequest,
                    "Each rule adds at least one tag.",
                )
                .with_details(json!({ "field": "tags", "rule": index })),
            ));
        }
        rules.push(Rule { q, tags });
    }
    let state = &ctx.state;
    let created = state
        .store
        .set_rules(&inbox, rules.clone(), state.clock.now())
        .await?;
    if created {
        state.hub.publish(Event::InboxCreated {
            inbox: inbox.clone(),
        });
    }
    state.hub.publish(Event::InboxUpdated { inbox });
    Ok(Json(RuleList { items: rules }))
}

/// Sends the message to the relay from `config.toml`, unchanged apart from an optional
/// `From` and subject prefix. Recipients default to the envelope recipients, and each has to
/// pass the allowlist before anything connects. The release is recorded on the message
/// whatever the relay answers; a refusal is `relay_failed` with the relay's reply.
#[utoipa::path(
    post,
    path = "/api/messages/{id}/release",
    tag = "messages",
    params(("id" = String, Path, description = "A message id, or `latest`"), MessageArgs),
    request_body = ReleaseRequest,
    responses(
        (status = 200, description = "The relay took the message", body = Release),
        (status = "default", description = "An error", body = ErrorBody),
    )
)]
pub async fn release(
    State(ctx): State<Ctx>,
    Path(id): Path<String>,
    QueryArgs(args): QueryArgs<MessageArgs>,
    JsonBody(request): JsonBody<ReleaseRequest>,
) -> Result<Json<Release>, Failure> {
    let id = resolve(&ctx, &id, args.inbox.as_deref()).await?;
    let release = relay::release(&ctx.state, id, request)
        .await
        .map_err(|error| match error {
            ReleaseError::NotConfigured => Failure::new(
                ErrorCode::RelayNotConfigured,
                "No relay is configured. Add a [relay] table to config.toml and restart.",
            ),
            ReleaseError::NotFound => Failure::not_found("message", "No such message."),
            ReleaseError::Invalid { message, field } => {
                Failure::invalid_request(message, Some(field))
            }
            ReleaseError::Blocked(recipients) => Failure(
                ApiError::new(
                    ErrorCode::ReleaseBlocked,
                    format!(
                        "Not on the relay's allowlist: {}. Nothing was sent.",
                        recipients.join(", ")
                    ),
                )
                .with_details(json!({ "recipients": recipients })),
            ),
            ReleaseError::Store(error) => error.into(),
        })?;
    if !release.ok {
        return Err(Failure(
            ApiError::new(
                ErrorCode::RelayFailed,
                format!("The relay did not take the message: {}", release.reply),
            )
            .with_details(json!({ "reply": release.reply })),
        ));
    }
    Ok(Json(release))
}
