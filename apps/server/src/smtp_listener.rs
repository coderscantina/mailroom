//! The SMTP listener: accepts connections, runs `mailroom-smtp` sessions and commits each
//! message through the store, then publishes it on the hub. A session answers 250 only
//! after the commit.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use mailroom_api::InboxName;
use mailroom_smtp::{Delivery, Handler, Rejection};
use mailroom_store::{Envelope, IngestedMessage, StoreError};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;

use crate::ingest::ingest;
use crate::state::State;

/// Sessions served at once. One more is turned away with 421.
const MAX_SESSIONS: usize = 256;

/// Binds `--smtp-bind` and serves until shutdown.
pub async fn run(state: Arc<State>) -> anyhow::Result<()> {
    let addr = state.config.smtp_bind;
    let listener = TcpListener::bind(addr)
        .await
        .map_err(|e| anyhow::anyhow!("SMTP cannot bind {addr}: {e}"))?;
    tracing::info!("SMTP listening on {}", listener.local_addr()?);
    serve(listener, state).await
}

/// Serves SMTP on a bound listener until shutdown. Sessions still open then end with the
/// process: a message they have not been told 250 for may or may not be stored.
pub async fn serve(listener: TcpListener, state: Arc<State>) -> anyhow::Result<()> {
    let config = Arc::new(mailroom_smtp::Config {
        max_message_size: state.config.max_message_size,
        max_recipients: state.config.max_recipients,
        ..mailroom_smtp::Config::default()
    });
    let sessions = Arc::new(Semaphore::new(MAX_SESSIONS));
    loop {
        let (mut stream, peer) = tokio::select! {
            () = state.shutdown.wait() => return Ok(()),
            accepted = listener.accept() => match accepted {
                Ok(accepted) => accepted,
                Err(error) => {
                    // Out of file descriptors, most likely. Wait for sessions to end.
                    tracing::warn!("SMTP accept failed: {error}");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
            },
        };
        let Ok(slot) = Arc::clone(&sessions).try_acquire_owned() else {
            tokio::spawn(async move {
                let _ = stream
                    .write_all(b"421 4.3.2 Too many connections, try again\r\n")
                    .await;
            });
            continue;
        };
        // Replies are short and the client waits for each, so they go out without delay.
        let _ = stream.set_nodelay(true);
        let session = Session {
            state: Arc::clone(&state),
            peer,
        };
        let config = Arc::clone(&config);
        tokio::spawn(async move {
            if let Err(error) = mailroom_smtp::serve(stream, &config, &session).await {
                tracing::debug!("SMTP session with {peer} ended: {error}");
            }
            drop(slot);
        });
    }
}

/// One connection's link to the store.
struct Session {
    state: Arc<State>,
    peer: SocketAddr,
}

impl Handler for Session {
    /// Routes the message per decision 0004: the AUTH username names the inbox, `default`
    /// without one. The store lets an `X-Inbox` header win over both.
    async fn deliver(&self, delivery: Delivery) -> Result<String, Rejection> {
        let inbox = delivery
            .username
            .as_deref()
            .and_then(InboxName::normalize)
            .unwrap_or_else(InboxName::default_inbox);
        let message = IngestedMessage {
            inbox,
            received_at: self.state.clock.now(),
            envelope: Envelope {
                mail_from: delivery.mail_from,
                rcpt_to: delivery.rcpt_to,
            },
            smtp_username: delivery.username,
            client_addr: Some(self.peer),
            helo: delivery.helo,
            raw: delivery.data,
        };
        match ingest(&self.state, message).await {
            Ok(committed) => Ok(committed.summary.id.to_string()),
            Err(StoreError::InsufficientStorage) => Err(Rejection::InsufficientStorage),
            Err(StoreError::Busy) => Err(Rejection::Busy),
            Err(error) => {
                tracing::error!("storing a message from {} failed: {error}", self.peer);
                Err(Rejection::Failed)
            }
        }
    }
}
