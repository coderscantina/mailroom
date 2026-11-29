//! `GET /api/events`: live events over SSE (decision 0007). Each frame has `id: <boot>:<seq>`,
//! `event` and JSON `data`. A reconnect with `Last-Event-ID` replays what the topic rings still
//! hold and sends `resync` for the rest.

use std::collections::VecDeque;
use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::sse::{Event as Frame, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures_util::Stream;
use mailroom_api::ErrorBody;
use serde::Deserialize;
use tokio::sync::broadcast::error::RecvError;
use utoipa::IntoParams;

use super::Ctx;
use super::error::{Failure, QueryArgs};
use crate::hub::{Published, Resume, Topic};
use crate::state;

/// Topics one stream may carry.
pub const MAX_TOPICS: usize = 32;
const KEEPALIVE: Duration = Duration::from_secs(15);

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct EventsQuery {
    /// Comma-separated topics: `inboxes`, `inbox:<name>`, `message:<id>`. At most 32.
    #[param(example = "inboxes,inbox:shop")]
    topics: Option<String>,
}

/// Live events for the given topics. Send `Last-Event-ID` to resume.
#[utoipa::path(
    get,
    path = "/api/events",
    tag = "events",
    params(
        EventsQuery,
        ("Last-Event-ID" = Option<String>, Header, description = "The `id` of the last frame received, `<boot>:<seq>`"),
    ),
    responses(
        (status = 200, description = "A text/event-stream. The `data` of each event name is listed in the components as InboxRef, InboxCounts, MessageSummary, MessageIds, MessageRef, MessageReleased and Resync.", content_type = "text/event-stream"),
        (status = "default", description = "An error", body = ErrorBody),
    )
)]
pub async fn events(
    State(ctx): State<Ctx>,
    headers: HeaderMap,
    QueryArgs(query): QueryArgs<EventsQuery>,
) -> Result<Response, Failure> {
    let topics = parse_topics(query.topics.as_deref().unwrap_or_default())?;
    let resume = headers
        .get("last-event-id")
        .and_then(|v| v.to_str().ok())
        .map(|raw| {
            raw.parse::<Resume>()
                .unwrap_or_else(|()| unreadable_resume())
        });

    let hub = &ctx.state.hub;
    let subscription = hub.subscribe_topics(&topics, resume.as_ref());
    let boot: Arc<str> = hub.boot().into();
    let mut pending = VecDeque::new();
    for topic in &subscription.resync {
        pending.push_back(resync(&boot, subscription.head, topic));
    }
    for published in &subscription.replay {
        pending.extend(frames(&boot, published, &topics));
    }
    let stream = Live {
        state: Arc::clone(&ctx.state),
        boot,
        topics,
        pending,
        rx: subscription.rx,
    }
    .into_stream();

    let mut response = Sse::new(stream)
        .keep_alive(KeepAlive::new().interval(KEEPALIVE).text("keepalive"))
        .into_response();
    // Proxies such as nginx otherwise hold frames back.
    response
        .headers_mut()
        .insert("x-accel-buffering", HeaderValue::from_static("no"));
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    Ok(response)
}

/// A `Last-Event-ID` that is not ours: resume from nothing, so every topic resyncs.
fn unreadable_resume() -> Resume {
    Resume {
        boot: String::new(),
        seq: 0,
    }
}

fn parse_topics(raw: &str) -> Result<Vec<Topic>, Failure> {
    let mut topics: Vec<Topic> = Vec::new();
    for name in raw
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        let topic = name
            .parse::<Topic>()
            .map_err(|error| Failure::invalid_request(error.to_string(), Some("topics")))?;
        if !topics.contains(&topic) {
            topics.push(topic);
        }
    }
    if topics.is_empty() {
        return Err(Failure::invalid_request(
            "Name at least one topic, such as ?topics=inboxes.",
            Some("topics"),
        ));
    }
    if topics.len() > MAX_TOPICS {
        return Err(Failure::invalid_request(
            format!("A stream carries at most {MAX_TOPICS} topics. Open another one for the rest."),
            Some("topics"),
        ));
    }
    Ok(topics)
}

fn frame(boot: &str, seq: u64, name: &str, data: &serde_json::Value) -> Frame {
    Frame::default()
        .id(format!("{boot}:{seq}"))
        .event(name)
        .data(data.to_string())
}

fn resync(boot: &str, head: u64, topic: &Topic) -> Frame {
    frame(
        boot,
        head,
        "resync",
        &serde_json::json!({ "topic": topic.to_string() }),
    )
}

/// One frame per subscribed topic the event goes to.
fn frames<'a>(
    boot: &'a str,
    published: &'a Published,
    topics: &'a [Topic],
) -> impl Iterator<Item = Frame> + 'a {
    published
        .event
        .topics()
        .into_iter()
        .filter(|topic| topics.contains(topic))
        .map(move |topic| {
            frame(
                boot,
                published.seq,
                published.event.name(),
                &published.event.data_for(&topic),
            )
        })
}

/// An open stream. It ends when the client goes away (the response drops it) or the server
/// shuts down.
struct Live {
    state: Arc<state::State>,
    boot: Arc<str>,
    topics: Vec<Topic>,
    pending: VecDeque<Frame>,
    rx: tokio::sync::broadcast::Receiver<Arc<Published>>,
}

impl Live {
    fn into_stream(self) -> impl Stream<Item = Result<Frame, Infallible>> {
        futures_util::stream::unfold(self, |mut live| async move {
            loop {
                if let Some(next) = live.pending.pop_front() {
                    return Some((Ok(next), live));
                }
                let received = tokio::select! {
                    () = live.state.shutdown.wait() => return None,
                    received = live.rx.recv() => received,
                };
                match received {
                    Ok(published) => {
                        let batch: Vec<Frame> =
                            frames(&live.boot, &published, &live.topics).collect();
                        live.pending.extend(batch);
                    }
                    // Too far behind to know what was missed: every topic re-reads.
                    Err(RecvError::Lagged(_)) => {
                        let head = live.state.hub.head();
                        let batch: Vec<Frame> = live
                            .topics
                            .iter()
                            .map(|topic| resync(&live.boot, head, topic))
                            .collect();
                        live.pending.extend(batch);
                    }
                    Err(RecvError::Closed) => return None,
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topics_are_validated_and_deduplicated() {
        let topics = parse_topics("inboxes, inbox:Shop,inbox:shop").unwrap();
        assert_eq!(topics.len(), 2);
        assert!(parse_topics("").is_err());
        assert!(parse_topics("inbox:").is_err());
        let many: Vec<String> = (0..33).map(|n| format!("inbox:i{n}")).collect();
        assert!(parse_topics(&many.join(",")).is_err());
    }
}
