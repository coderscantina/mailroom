//! What happens around a commit: the store commits the message, then the hub hears about it.
//! SMTP sessions and the timed retention pass go through here, and `POST /api/messages` can
//! use [`ingest`] the same way.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mailroom_api::{Address, Id, InboxName};
use mailroom_store::{Committed, Envelope, IngestedMessage};

use crate::hub::{Event, Hub};
use crate::state::State;

/// How often retention runs without a commit asking for it.
const RETENTION_INTERVAL: Duration = Duration::from_secs(60);

/// The shortest gap between two `inbox.counts` events of one inbox.
const COUNTS_INTERVAL: Duration = Duration::from_millis(250);

/// A change that touches more messages than this sends `inbox.changed` in place of their ids.
pub(crate) const MAX_EVENT_IDS: usize = 500;

/// Commits one message and publishes its events: `inbox.created` for a new inbox,
/// `message.added`, `message.deleted` for what the count cap removed, and `inbox.counts`.
/// It returns after the commit, so the caller may acknowledge the message then.
pub async fn ingest(state: &State, message: IngestedMessage) -> mailroom_store::Result<Committed> {
    let committed = state.store.commit(message).await?;
    let inbox = &committed.summary.inbox;
    if committed.inbox_created {
        state.hub.publish(Event::InboxCreated {
            inbox: inbox.clone(),
        });
    }
    state
        .hub
        .publish(Event::MessageAdded(Box::new(committed.summary.clone())));
    publish_deleted(&state.hub, inbox, &committed.deleted);
    state
        .counts
        .changed(&state.hub, inbox, committed.total, committed.unread);
    Ok(committed)
}

/// The envelope of a message that came without SMTP, as `POST /api/messages` and
/// `mailroom ingest` build it: the sender is `from` or the `From` address, the recipients
/// are `to` or every `To`, `Cc` and `Bcc` address.
pub fn envelope(raw: &[u8], from: Option<String>, to: Vec<String>) -> Envelope {
    let headers = mailroom_mail::Mail::parse(raw).ingest(&[]);
    let address = |address: &Address| address.address.clone();
    Envelope {
        mail_from: from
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
    }
}

/// One retention pass at the clock's time, with its events. Returns how many messages went.
pub async fn retain(state: &State) -> mailroom_store::Result<usize> {
    let purged = state.store.retain(state.clock.now()).await?;
    for inbox in &purged {
        publish_deleted(&state.hub, &inbox.inbox, &inbox.ids);
        state
            .counts
            .changed(&state.hub, &inbox.inbox, inbox.total, inbox.unread);
    }
    Ok(purged.iter().map(|inbox| inbox.ids.len()).sum())
}

/// Runs retention every minute until shutdown.
pub async fn retain_on_timer(state: Arc<State>) -> anyhow::Result<()> {
    let mut timer = tokio::time::interval(RETENTION_INTERVAL);
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            () = state.shutdown.wait() => return Ok(()),
            _ = timer.tick() => match retain(&state).await {
                Ok(0) => {}
                Ok(deleted) => tracing::info!("retention deleted {deleted} messages"),
                Err(error) => tracing::error!("retention failed: {error}"),
            },
        }
    }
}

/// `message.deleted` with the ids, or `inbox.changed` for more than [`MAX_EVENT_IDS`].
pub(crate) fn publish_deleted(hub: &Hub, inbox: &InboxName, ids: &[Id]) {
    let inbox = inbox.clone();
    match ids.len() {
        0 => {}
        1..=MAX_EVENT_IDS => {
            hub.publish(Event::MessageDeleted {
                inbox,
                ids: ids.to_vec(),
            });
        }
        _ => {
            hub.publish(Event::InboxChanged { inbox });
        }
    }
}

/// Sends `inbox.counts` at most every 250 ms per inbox. The first change goes out at once.
/// Changes inside the gap are held back, and the latest of them goes out when it ends, so
/// the last event always carries the current counts.
#[derive(Debug, Clone, Default)]
pub struct CountsThrottle {
    /// Inboxes inside their gap, each with the counts still to send.
    waiting: Arc<Mutex<HashMap<InboxName, Option<Counts>>>>,
}

/// An inbox's total and unread counts.
type Counts = (u32, u32);

impl CountsThrottle {
    pub fn changed(&self, hub: &Hub, inbox: &InboxName, total: u32, unread: u32) {
        let mut waiting = self.waiting.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(held) = waiting.get_mut(inbox) {
            *held = Some((total, unread));
            return;
        }
        waiting.insert(inbox.clone(), None);
        drop(waiting);
        publish_counts(hub, inbox, total, unread);

        let (throttle, hub, inbox) = (self.clone(), hub.clone(), inbox.clone());
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(COUNTS_INTERVAL).await;
                let mut waiting = throttle.waiting.lock().unwrap_or_else(|e| e.into_inner());
                let held = waiting.get_mut(&inbox).and_then(Option::take);
                let Some((total, unread)) = held else {
                    // A quiet gap: the next change goes out at once again.
                    waiting.remove(&inbox);
                    return;
                };
                drop(waiting);
                publish_counts(&hub, &inbox, total, unread);
            }
        });
    }
}

fn publish_counts(hub: &Hub, inbox: &InboxName, total: u32, unread: u32) {
    hub.publish(Event::InboxCounts {
        inbox: inbox.clone(),
        total,
        unread,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn counts_go_out_at_once_and_then_at_most_every_250_ms() {
        let hub = Hub::new(64);
        let mut events = hub.subscribe();
        let throttle = CountsThrottle::default();
        let shop = InboxName::normalize("shop").unwrap();
        let mut seen = async |wait_ms| {
            tokio::time::sleep(Duration::from_millis(wait_ms)).await;
            let mut totals = Vec::new();
            while let Ok(published) = events.try_recv() {
                if let Event::InboxCounts { total, .. } = published.event {
                    totals.push(total);
                }
            }
            totals
        };

        for total in 1..=3 {
            throttle.changed(&hub, &shop, total, total);
        }
        // The first change is out. The other two wait, and only the last of them is sent.
        assert_eq!(seen(1).await, [1]);
        assert_eq!(seen(250).await, [3]);
        assert_eq!(seen(600).await, [0; 0]);
        // After a quiet gap the next change goes out at once.
        throttle.changed(&hub, &shop, 4, 4);
        assert_eq!(seen(1).await, [4]);
    }
}
