//! The `mailroom` server: startup, config, the live hub, the SMTP and HTTP listeners, MCP and
//! the client commands.

pub mod cli;
pub mod clock;
pub mod config;
pub mod http;
pub mod hub;
pub mod ingest;
pub mod mcp;
pub mod relay;
pub mod smtp_listener;
pub mod state;
pub mod wait;

use tokio::task::JoinSet;

use crate::clock::Clock;
use crate::config::ServeArgs;
use crate::state::State;

/// `mailroom serve`: builds the state, runs SMTP and HTTP until ctrl-c, SIGTERM or until one
/// of them fails, then stops both and waits for them to drain.
pub async fn serve(args: ServeArgs) -> anyhow::Result<()> {
    // Before anything binds: a public bind without a token refuses to start.
    let access = http::Access::from_args(&args)?;
    if !args.smtp_bind.ip().is_loopback() && args.smtp_auth_file.is_none() {
        tracing::warn!(
            "SMTP listens on {} without an auth file: anyone who can reach the port can send mail into Mailroom",
            args.smtp_bind
        );
    }
    let state = State::new(args, Clock::system()).await?;
    tracing::info!("data dir {}", state.store.data_dir().display());

    let mut tasks = JoinSet::new();
    tasks.spawn(smtp_listener::run(state.clone()));
    tasks.spawn(ingest::retain_on_timer(state.clone()));
    tasks.spawn(http::serve(state.clone(), access));

    let mut result = tokio::select! {
        signal = stop_signal() => signal,
        Some(done) = tasks.join_next() => done.map_err(anyhow::Error::from).and_then(|r| r),
    };
    tracing::info!("shutting down");
    state.shutdown.trigger();
    while let Some(done) = tasks.join_next().await {
        let finished = done.map_err(anyhow::Error::from).and_then(|r| r);
        result = result.and(finished);
    }
    // Checkpoints the write-ahead log, so the next start has nothing to replay.
    state.store.close().await;
    result
}

/// Resolves on ctrl-c, and on Unix also on SIGTERM, which service managers and CI send.
async fn stop_signal() -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut term = signal(SignalKind::terminate())?;
        tokio::select! {
            signal = tokio::signal::ctrl_c() => signal?,
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    tokio::signal::ctrl_c().await?;
    Ok(())
}
