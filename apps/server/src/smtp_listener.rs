//! The SMTP listener: accepts connections, runs `mailroom-smtp` sessions and commits each
//! message through the store, then publishes it on the hub. Milestone 02 owns this module.
//! Until then it binds and turns every connection away with 421.

use std::sync::Arc;

use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;

use crate::state::State;

/// Binds `--smtp-bind` and serves until shutdown.
pub async fn run(state: Arc<State>) -> anyhow::Result<()> {
    let addr = state.config.smtp_bind;
    let listener = TcpListener::bind(addr)
        .await
        .map_err(|e| anyhow::anyhow!("SMTP cannot bind {addr}: {e}"))?;
    tracing::info!("SMTP listening on {}", listener.local_addr()?);
    loop {
        tokio::select! {
            () = state.shutdown.wait() => return Ok(()),
            accepted = listener.accept() => {
                let (mut stream, _) = accepted?;
                tokio::spawn(async move {
                    let _ = stream.write_all(b"421 4.3.2 SMTP is not built yet\r\n").await;
                });
            }
        }
    }
}
