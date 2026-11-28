//! The in-process live hub (decision 0007). Writers
//! publish an [`Event`] after their commit; SSE streams, waits and MCP sessions subscribe.
//! Milestone 03 builds the per-topic resume ring and SSE on top of it.

use std::fmt;
use std::sync::{Arc, Mutex};

use mailroom_api::{Id, InboxName, MessageSummary};
use serde::Serialize;
use tokio::sync::broadcast;

/// A live event from the API contract's Live events table. Serializing it gives the frame's
/// `data`; [`Event::name`] gives its `event` and [`Event::topic`] the topic it belongs to.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Event {
    /// First mail to a name, or a settings change on a new name.
    InboxCreated {
        inbox: InboxName,
    },
    InboxUpdated {
        inbox: InboxName,
    },
    InboxDeleted {
        inbox: InboxName,
    },
    /// An inbox's counts changed. Senders throttle it to every 250 ms per inbox.
    InboxCounts {
        inbox: InboxName,
        total: u32,
        unread: u32,
    },
    /// A message was committed.
    MessageAdded(Box<MessageSummary>),
    MessageUpdated {
        inbox: InboxName,
        ids: Vec<Id>,
    },
    /// Deleted by a request or by retention.
    MessageDeleted {
        inbox: InboxName,
        ids: Vec<Id>,
    },
    /// One change touched more than 500 messages, such as a purge: re-read the list.
    InboxChanged {
        inbox: InboxName,
    },
}

impl Event {
    /// The SSE `event` name.
    pub fn name(&self) -> &'static str {
        match self {
            Self::InboxCreated { .. } => "inbox.created",
            Self::InboxUpdated { .. } => "inbox.updated",
            Self::InboxDeleted { .. } => "inbox.deleted",
            Self::InboxCounts { .. } => "inbox.counts",
            Self::MessageAdded(_) => "message.added",
            Self::MessageUpdated { .. } => "message.updated",
            Self::MessageDeleted { .. } => "message.deleted",
            Self::InboxChanged { .. } => "inbox.changed",
        }
    }

    pub fn topic(&self) -> Topic {
        match self {
            Self::InboxCreated { .. }
            | Self::InboxUpdated { .. }
            | Self::InboxDeleted { .. }
            | Self::InboxCounts { .. } => Topic::Inboxes,
            Self::MessageAdded(summary) => Topic::Inbox(summary.inbox.clone()),
            Self::MessageUpdated { inbox, .. }
            | Self::MessageDeleted { inbox, .. }
            | Self::InboxChanged { inbox } => Topic::Inbox(inbox.clone()),
        }
    }
}

/// A topic a stream subscribes to: `inboxes` or `inbox:<name>`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Topic {
    Inboxes,
    Inbox(InboxName),
}

impl fmt::Display for Topic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Inboxes => f.write_str("inboxes"),
            Self::Inbox(name) => write!(f, "inbox:{name}"),
        }
    }
}

/// An event with its place in the stream. `seq` is one counter across all topics, starting
/// at 1; the SSE id is `<boot>:<seq>`.
#[derive(Debug, Clone, PartialEq)]
pub struct Published {
    pub seq: u64,
    pub event: Event,
}

/// Cheap to clone. A subscriber that falls more than `capacity` events behind gets
/// `RecvError::Lagged` and should resync.
#[derive(Debug, Clone)]
pub struct Hub {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    boot: String,
    /// Held while sending, so `seq` order and delivery order are the same.
    seq: Mutex<u64>,
    tx: broadcast::Sender<Arc<Published>>,
}

impl Hub {
    pub fn new(capacity: usize) -> Self {
        let (tx, _) = broadcast::channel(capacity);
        Self {
            inner: Arc::new(Inner {
                boot: ulid::Ulid::generate().to_string(),
                seq: Mutex::new(0),
                tx,
            }),
        }
    }

    /// Random per server start.
    pub fn boot(&self) -> &str {
        &self.inner.boot
    }

    /// Sends `event` to every current subscriber and returns its `seq`.
    pub fn publish(&self, event: Event) -> u64 {
        let mut seq = self.inner.seq.lock().unwrap_or_else(|e| e.into_inner());
        *seq += 1;
        // No subscribers is not an error: nobody is listening yet.
        let _ = self.inner.tx.send(Arc::new(Published { seq: *seq, event }));
        *seq
    }

    /// Events published from now on. Subscribe before reading the store, so nothing
    /// committed in between is missed.
    pub fn subscribe(&self) -> broadcast::Receiver<Arc<Published>> {
        self.inner.tx.subscribe()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn shop() -> InboxName {
        InboxName::normalize("shop").unwrap()
    }

    #[tokio::test]
    async fn subscribers_get_events_in_seq_order() {
        let hub = Hub::new(16);
        let mut rx = hub.subscribe();
        assert_eq!(hub.publish(Event::InboxCreated { inbox: shop() }), 1);
        assert_eq!(hub.publish(Event::InboxChanged { inbox: shop() }), 2);
        let first = rx.recv().await.unwrap();
        let second = rx.recv().await.unwrap();
        assert_eq!((first.seq, first.event.name()), (1, "inbox.created"));
        assert_eq!(first.event.topic().to_string(), "inboxes");
        assert_eq!((second.seq, second.event.name()), (2, "inbox.changed"));
        assert_eq!(second.event.topic().to_string(), "inbox:shop");
    }

    #[test]
    fn event_data_matches_the_contract() {
        let counts = Event::InboxCounts {
            inbox: shop(),
            total: 12,
            unread: 3,
        };
        assert_eq!(
            serde_json::to_value(&counts).unwrap(),
            json!({ "inbox": "shop", "total": 12, "unread": 3 })
        );
        let deleted = Event::MessageDeleted {
            inbox: shop(),
            ids: vec!["01JDXK3M8Q2V7T5R9W4Y6Z0ABC".parse().unwrap()],
        };
        assert_eq!(
            serde_json::to_value(&deleted).unwrap(),
            json!({ "inbox": "shop", "ids": ["01JDXK3M8Q2V7T5R9W4Y6Z0ABC"] })
        );
    }
}
