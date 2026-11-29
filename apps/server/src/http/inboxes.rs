//! One inbox and its settings: retention caps, plus-address tags and the chaos triggers.

use axum::Json;
use axum::extract::{Path, State};
use mailroom_api::{ErrorBody, Inbox, InboxName, InboxPatch};

use super::Ctx;
use super::error::{Failure, JsonBody};
use crate::hub::Event;
use crate::ingest;

/// One inbox with its settings.
#[utoipa::path(
    get,
    path = "/api/inboxes/{inbox}",
    tag = "inboxes",
    params(("inbox" = String, Path, description = "The inbox name, normalized")),
    responses(
        (status = 200, description = "The inbox", body = Inbox),
        (status = "default", description = "An error", body = ErrorBody),
    )
)]
pub async fn get(
    State(ctx): State<Ctx>,
    Path(inbox): Path<String>,
) -> Result<Json<Inbox>, Failure> {
    let inbox = inbox_name(&inbox)?;
    let found = ctx.state.store.inbox(&inbox).await?;
    found
        .map(Json)
        .ok_or_else(|| Failure::not_found("inbox", "No such inbox."))
}

/// Changes settings: each key in the body replaces its setting, the rest stay. An unknown
/// name is created first, as a first mail would. Chaos applies from the next SMTP command
/// and the caps at once.
#[utoipa::path(
    patch,
    path = "/api/inboxes/{inbox}",
    tag = "inboxes",
    params(("inbox" = String, Path, description = "The inbox name, normalized")),
    request_body = InboxPatch,
    responses(
        (status = 200, description = "The inbox after the change", body = Inbox),
        (status = "default", description = "An error", body = ErrorBody),
    )
)]
pub async fn patch(
    State(ctx): State<Ctx>,
    Path(inbox): Path<String>,
    JsonBody(patch): JsonBody<InboxPatch>,
) -> Result<Json<Inbox>, Failure> {
    let inbox = inbox_name(&inbox)?;
    check(&patch)?;
    let state = &ctx.state;
    let now = state.clock.now();
    let (mut patched, created) = state.store.patch_inbox(&inbox, patch, now).await?;
    if created {
        state.hub.publish(Event::InboxCreated {
            inbox: inbox.clone(),
        });
    }
    state.hub.publish(Event::InboxUpdated {
        inbox: inbox.clone(),
    });
    // A lower cap takes its mail now, not at the next commit or the next minute.
    if patch.max_messages.is_some() || patch.max_age_hours.is_some() {
        let purged = ingest::retain(state).await?;
        if purged > 0
            && let Some(current) = state.store.inbox(&inbox).await?
        {
            patched = current;
        }
    }
    Ok(Json(patched))
}

fn inbox_name(name: &str) -> Result<InboxName, Failure> {
    InboxName::normalize(name).ok_or_else(|| {
        Failure::invalid_request("The inbox name is empty after normalizing.", Some("inbox"))
    })
}

/// The ranges the API contract gives each setting.
fn check(patch: &InboxPatch) -> Result<(), Failure> {
    for (field, cap) in [
        ("max_messages", patch.max_messages),
        ("max_age_hours", patch.max_age_hours),
    ] {
        if cap == Some(Some(0)) {
            return Err(Failure::invalid_request(
                format!("{field} is at least 1. Send null to turn the cap off."),
                Some(field),
            ));
        }
    }
    let chaos = patch.chaos.unwrap_or_default();
    for (name, trigger) in chaos.triggers() {
        let Some(trigger) = trigger else { continue };
        if !(400..=599).contains(&trigger.code) {
            return Err(Failure::invalid_request(
                "A chaos code is an SMTP error code from 400 to 599.",
                Some(&format!("chaos.{name}.code")),
            ));
        }
        if trigger.probability > 100 {
            return Err(Failure::invalid_request(
                "A chaos probability is a percentage from 0 to 100.",
                Some(&format!("chaos.{name}.probability")),
            ));
        }
    }
    Ok(())
}
