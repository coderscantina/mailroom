//! The `data` of each live event on `GET /api/events`, and the table of event names. The hub
//! in the server publishes these shapes; its tests check that they match.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::{Id, InboxName, MessageSummary};

/// `inbox.created`, `inbox.updated`, `inbox.deleted` and `inbox.changed`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct InboxRef {
    pub inbox: InboxName,
}

/// `inbox.counts`: an inbox's counts after a change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct InboxCounts {
    pub inbox: InboxName,
    pub total: u32,
    pub unread: u32,
}

/// `message.updated` and `message.deleted` on an `inbox:<name>` topic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct MessageIds {
    pub inbox: InboxName,
    pub ids: Vec<Id>,
}

/// `message.updated`, `message.deleted` and `message.link_checked` on a `message:<id>` topic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct MessageRef {
    pub id: Id,
}

/// `message.released`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct MessageReleased {
    pub id: Id,
    pub release_id: Id,
    pub ok: bool,
}

/// `resync`: the stream could not replay this topic. Re-read it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct Resync {
    pub topic: String,
}

/// One row of the API contract's live events table.
pub struct EventKind {
    /// The SSE `event` field.
    pub name: &'static str,
    /// The TypeScript name of its `data`, from ts-rs.
    pub data: fn(&ts_rs::Config) -> String,
}

const fn kind<T: TS>(name: &'static str) -> EventKind {
    EventKind {
        name,
        data: <T as TS>::name,
    }
}

/// Every live event. `message.updated` and `message.deleted` carry [`MessageIds`] on an inbox
/// topic and [`MessageRef`] on a message topic; the table lists the inbox form.
pub const EVENTS: &[EventKind] = &[
    kind::<InboxRef>("inbox.created"),
    kind::<InboxRef>("inbox.updated"),
    kind::<InboxRef>("inbox.deleted"),
    kind::<InboxCounts>("inbox.counts"),
    kind::<MessageSummary>("message.added"),
    kind::<MessageIds>("message.updated"),
    kind::<MessageIds>("message.deleted"),
    kind::<InboxRef>("inbox.changed"),
    kind::<MessageReleased>("message.released"),
    kind::<MessageRef>("message.link_checked"),
    kind::<Resync>("resync"),
];
