//! The in-process live hub (decision 0007). Writers publish an [`Event`] after their commit;
//! SSE streams, waits and MCP sessions subscribe. Each topic keeps its recent events in a
//! small in-memory ring, so a reconnecting stream replays what it missed.

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::str::FromStr;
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
    /// A release ran, whatever the relay answered.
    MessageReleased {
        id: Id,
        release_id: Id,
        ok: bool,
    },
    /// `POST /api/messages/{id}/link-check` stored a new result.
    MessageLinkChecked {
        id: Id,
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
            Self::MessageReleased { .. } => "message.released",
            Self::MessageLinkChecked { .. } => "message.link_checked",
        }
    }

    /// The main topic: `inboxes` for inbox events, the inbox's topic for message events.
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
            Self::MessageReleased { id, .. } => Topic::Message(*id),
            Self::MessageLinkChecked { id } => Topic::Message(*id),
        }
    }

    /// Every topic the event goes to: the main topic, and for an update or delete also each
    /// message's own topic.
    pub fn topics(&self) -> Vec<Topic> {
        let mut topics = vec![self.topic()];
        if let Self::MessageUpdated { ids, .. } | Self::MessageDeleted { ids, .. } = self {
            topics.extend(ids.iter().copied().map(Topic::Message));
        }
        topics
    }

    /// The frame's `data` on `topic`. A message topic gets `{ id }`, every other topic the
    /// event itself.
    pub fn data_for(&self, topic: &Topic) -> serde_json::Value {
        match (self, topic) {
            (Self::MessageUpdated { .. } | Self::MessageDeleted { .. }, Topic::Message(id)) => {
                serde_json::json!({ "id": id })
            }
            _ => serde_json::to_value(self).expect("events serialize"),
        }
    }
}

/// A topic a stream subscribes to: `inboxes`, `inbox:<name>` or `message:<id>`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Topic {
    Inboxes,
    Inbox(InboxName),
    Message(Id),
}

impl Topic {
    /// Events a topic keeps for resume. Message topics see few events and there can be many.
    fn ring_capacity(&self) -> usize {
        match self {
            Self::Inboxes | Self::Inbox(_) => 256,
            Self::Message(_) => 16,
        }
    }
}

impl fmt::Display for Topic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Inboxes => f.write_str("inboxes"),
            Self::Inbox(name) => write!(f, "inbox:{name}"),
            Self::Message(id) => write!(f, "message:{id}"),
        }
    }
}

/// A topic name that is none of `inboxes`, `inbox:<name>` and `message:<id>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidTopic(pub String);

impl fmt::Display for InvalidTopic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:?} is not a topic. Use inboxes, inbox:<name> or message:<id>",
            self.0
        )
    }
}

impl FromStr for Topic {
    type Err = InvalidTopic;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let invalid = || InvalidTopic(raw.to_owned());
        if raw == "inboxes" {
            return Ok(Self::Inboxes);
        }
        if let Some(name) = raw.strip_prefix("inbox:") {
            return InboxName::normalize(name)
                .map(Self::Inbox)
                .ok_or_else(invalid);
        }
        if let Some(id) = raw.strip_prefix("message:") {
            return id.parse().map(Self::Message).map_err(|_| invalid());
        }
        Err(invalid())
    }
}

/// An event with its place in the stream. `seq` is one counter across all topics, starting
/// at 1; the SSE id is `<boot>:<seq>`.
#[derive(Debug, Clone, PartialEq)]
pub struct Published {
    pub seq: u64,
    pub event: Event,
}

/// Topics the hub keeps rings for. Past it, the topic with the oldest event loses its ring.
const MAX_TOPICS: usize = 4096;

/// Cheap to clone. A subscriber that falls more than `capacity` events behind gets
/// `RecvError::Lagged` and should resync.
#[derive(Debug, Clone)]
pub struct Hub {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    boot: String,
    /// Held while publishing and subscribing, so `seq` order is delivery order and a new
    /// subscriber sees each event exactly once: in its replay or on its receiver.
    log: Mutex<Log>,
    tx: broadcast::Sender<Arc<Published>>,
}

#[derive(Debug, Default)]
struct Log {
    seq: u64,
    rings: HashMap<Topic, Ring>,
    /// The newest event of any ring dropped to stay under [`MAX_TOPICS`]. A topic without a
    /// ring cannot resume from before it.
    evicted_through: u64,
}

#[derive(Debug)]
struct Ring {
    events: VecDeque<Arc<Published>>,
    /// The newest event pushed out of this ring. Resuming from before it would skip it.
    dropped_through: u64,
}

impl Ring {
    fn last_seq(&self) -> u64 {
        self.events.back().map_or(self.dropped_through, |p| p.seq)
    }
}

impl Log {
    fn push(&mut self, topic: Topic, published: &Arc<Published>) {
        if !self.rings.contains_key(&topic) && self.rings.len() >= MAX_TOPICS {
            self.evict_oldest();
        }
        let capacity = topic.ring_capacity();
        // A new ring may stand for one evicted earlier, so it cannot vouch for older events.
        let evicted_through = self.evicted_through;
        let ring = self.rings.entry(topic).or_insert_with(|| Ring {
            events: VecDeque::new(),
            dropped_through: evicted_through,
        });
        if ring.events.len() == capacity
            && let Some(dropped) = ring.events.pop_front()
        {
            ring.dropped_through = dropped.seq;
        }
        ring.events.push_back(Arc::clone(published));
    }

    fn evict_oldest(&mut self) {
        let oldest = self
            .rings
            .iter()
            .min_by_key(|(_, ring)| ring.last_seq())
            .map(|(topic, ring)| (topic.clone(), ring.last_seq()));
        if let Some((topic, last)) = oldest {
            self.rings.remove(&topic);
            self.evicted_through = self.evicted_through.max(last);
        }
    }

    /// Whether `topic` can replay everything after `after`.
    fn holds_after(&self, topic: &Topic, after: u64) -> bool {
        match self.rings.get(topic) {
            Some(ring) => ring.dropped_through <= after,
            None => self.evicted_through <= after,
        }
    }
}

/// Where a reconnecting stream left off, from its `Last-Event-ID`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resume {
    pub boot: String,
    pub seq: u64,
}

impl FromStr for Resume {
    type Err = ();

    /// `<boot>:<seq>`.
    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let (boot, seq) = raw.trim().rsplit_once(':').ok_or(())?;
        Ok(Self {
            boot: boot.to_owned(),
            seq: seq.parse().map_err(|_| ())?,
        })
    }
}

/// A stream's start: what to replay, which topics must re-read, and the live receiver.
#[derive(Debug)]
pub struct Subscription {
    /// Events after the resume point on the subscribed topics, in `seq` order.
    pub replay: Vec<Arc<Published>>,
    /// Topics the resume point cannot be replayed for.
    pub resync: Vec<Topic>,
    /// The `seq` of the newest event at subscribe time.
    pub head: u64,
    pub rx: broadcast::Receiver<Arc<Published>>,
}

impl Hub {
    pub fn new(capacity: usize) -> Self {
        let (tx, _) = broadcast::channel(capacity);
        Self {
            inner: Arc::new(Inner {
                boot: ulid::Ulid::generate().to_string(),
                log: Mutex::new(Log::default()),
                tx,
            }),
        }
    }

    /// Random per server start.
    pub fn boot(&self) -> &str {
        &self.inner.boot
    }

    fn log(&self) -> std::sync::MutexGuard<'_, Log> {
        self.inner.log.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Sends `event` to every current subscriber, keeps it in its topics' rings and returns
    /// its `seq`.
    pub fn publish(&self, event: Event) -> u64 {
        let mut log = self.log();
        log.seq += 1;
        let seq = log.seq;
        let topics = event.topics();
        let published = Arc::new(Published { seq, event });
        for topic in topics {
            log.push(topic, &published);
        }
        // No subscribers is not an error: nobody is listening yet.
        let _ = self.inner.tx.send(published);
        seq
    }

    /// Events published from now on. Subscribe before reading the store, so nothing
    /// committed in between is missed.
    pub fn subscribe(&self) -> broadcast::Receiver<Arc<Published>> {
        self.inner.tx.subscribe()
    }

    /// The `seq` of the newest event, 0 before the first.
    pub fn head(&self) -> u64 {
        self.log().seq
    }

    /// Subscribes to `topics`, resuming after `resume` when it is from this boot and every
    /// topic's ring still holds what came after it. Other topics are listed for resync.
    pub fn subscribe_topics(&self, topics: &[Topic], resume: Option<&Resume>) -> Subscription {
        let log = self.log();
        let rx = self.inner.tx.subscribe();
        let head = log.seq;
        let after = resume.filter(|r| r.boot == self.inner.boot && r.seq <= head);
        let (mut replay, mut resync) = (Vec::new(), Vec::new());
        match (resume, after) {
            (None, _) => {}
            (Some(_), None) => resync.extend(topics.iter().cloned()),
            (Some(_), Some(after)) => {
                for topic in topics {
                    if !log.holds_after(topic, after.seq) {
                        resync.push(topic.clone());
                    } else if let Some(ring) = log.rings.get(topic) {
                        replay.extend(ring.events.iter().filter(|p| p.seq > after.seq).cloned());
                    }
                }
            }
        }
        replay.sort_by_key(|p| p.seq);
        replay.dedup_by_key(|p| p.seq);
        Subscription {
            replay,
            resync,
            head,
            rx,
        }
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

    fn counts(total: u32) -> Event {
        Event::InboxCounts {
            inbox: shop(),
            total,
            unread: 0,
        }
    }

    fn resume(hub: &Hub, seq: u64) -> Resume {
        Resume {
            boot: hub.boot().to_owned(),
            seq,
        }
    }

    #[test]
    fn a_resume_replays_only_the_subscribed_topics_after_it() {
        let hub = Hub::new(16);
        hub.publish(counts(1));
        hub.publish(Event::InboxChanged { inbox: shop() });
        hub.publish(counts(2));
        hub.publish(counts(3));
        let sub = hub.subscribe_topics(&[Topic::Inboxes], Some(&resume(&hub, 1)));
        let seqs: Vec<u64> = sub.replay.iter().map(|p| p.seq).collect();
        assert_eq!(seqs, [3, 4]);
        assert!(sub.resync.is_empty());
        assert_eq!(sub.head, 4);
    }

    #[test]
    fn another_boot_or_an_overrun_ring_resyncs() {
        let hub = Hub::new(16);
        let other = Resume {
            boot: "01OTHERBOOT".into(),
            seq: 0,
        };
        let sub = hub.subscribe_topics(&[Topic::Inboxes], Some(&other));
        assert_eq!(sub.resync, [Topic::Inboxes]);

        for total in 0..300 {
            hub.publish(counts(total));
        }
        let shop_topic = Topic::Inbox(shop());
        let sub = hub.subscribe_topics(
            &[Topic::Inboxes, shop_topic.clone()],
            Some(&resume(&hub, 10)),
        );
        assert_eq!(sub.resync, [Topic::Inboxes]);
        assert!(sub.replay.is_empty());
        let sub = hub.subscribe_topics(&[Topic::Inboxes], Some(&resume(&hub, 280)));
        assert_eq!(sub.replay.len(), 20);
    }

    #[test]
    fn an_evicted_topic_cannot_resume_from_before_its_eviction() {
        let hub = Hub::new(16);
        hub.publish(Event::MessageDeleted {
            inbox: shop(),
            ids: vec![id()],
        });
        for n in 0..MAX_TOPICS as u128 {
            hub.publish(Event::MessageUpdated {
                inbox: shop(),
                ids: vec![Id::from_ulid(ulid::Ulid(n + 1))],
            });
        }
        let gone = Topic::Message(id());
        let sub = hub.subscribe_topics(std::slice::from_ref(&gone), Some(&resume(&hub, 0)));
        assert_eq!(sub.resync, [gone]);
    }

    #[test]
    fn topics_parse_from_their_names() {
        assert_eq!("inboxes".parse(), Ok(Topic::Inboxes));
        assert_eq!("inbox:Shop".parse(), Ok(Topic::Inbox(shop())));
        let topic: Topic = format!("message:{}", id()).parse().unwrap();
        assert_eq!(topic.to_string(), format!("message:{}", id()));
        for bad in [
            "",
            "inbox:",
            "inbox:--",
            "message:nope",
            "inboxes:x",
            "tags",
        ] {
            assert!(bad.parse::<Topic>().is_err(), "{bad}");
        }
        assert_eq!(
            "01ABC:42".parse(),
            Ok(Resume {
                boot: "01ABC".into(),
                seq: 42
            })
        );
        assert!("42".parse::<Resume>().is_err());
    }

    fn id() -> Id {
        "01JDXK3M8Q2V7T5R9W4Y6Z0ABC".parse().unwrap()
    }

    #[test]
    fn every_event_matches_its_wire_type() {
        use mailroom_api::events::{self, EVENTS};
        let updated = Event::MessageUpdated {
            inbox: shop(),
            ids: vec![id()],
        };
        let check = |event: &Event, topic: &Topic| {
            assert!(
                EVENTS.iter().any(|kind| kind.name == event.name()),
                "{}",
                event.name()
            );
            let data = event.data_for(topic);
            let parsed = match (event, topic) {
                (Event::MessageReleased { .. }, _) => {
                    serde_json::from_value::<events::MessageReleased>(data.clone())
                        .map(|v| serde_json::to_value(v).unwrap())
                }
                (_, Topic::Message(_)) => {
                    serde_json::from_value::<events::MessageRef>(data.clone())
                        .map(|v| serde_json::to_value(v).unwrap())
                }
                (Event::InboxCounts { .. }, _) => {
                    serde_json::from_value::<events::InboxCounts>(data.clone())
                        .map(|v| serde_json::to_value(v).unwrap())
                }
                (Event::MessageUpdated { .. } | Event::MessageDeleted { .. }, _) => {
                    serde_json::from_value::<events::MessageIds>(data.clone())
                        .map(|v| serde_json::to_value(v).unwrap())
                }
                (Event::MessageAdded(_), _) => {
                    serde_json::from_value::<MessageSummary>(data.clone())
                        .map(|v| serde_json::to_value(v).unwrap())
                }
                _ => serde_json::from_value::<events::InboxRef>(data.clone())
                    .map(|v| serde_json::to_value(v).unwrap()),
            };
            assert_eq!(parsed.unwrap(), data);
        };
        for event in [
            Event::InboxCreated { inbox: shop() },
            Event::InboxUpdated { inbox: shop() },
            Event::InboxDeleted { inbox: shop() },
            counts(4),
            Event::MessageDeleted {
                inbox: shop(),
                ids: vec![id()],
            },
            Event::InboxChanged { inbox: shop() },
            Event::MessageReleased {
                id: id(),
                release_id: id(),
                ok: true,
            },
            Event::MessageLinkChecked { id: id() },
            updated.clone(),
        ] {
            for topic in event.topics() {
                check(&event, &topic);
            }
        }
        assert_eq!(
            updated.topics(),
            [Topic::Inbox(shop()), Topic::Message(id())]
        );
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
