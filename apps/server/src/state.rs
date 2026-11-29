//! What every task of `serve` shares: settings, the store, the live hub, the clock and the
//! shutdown signal.

use std::sync::Arc;

use mailroom_mail::check::LinkChecker;
use mailroom_store::{Store, StoreOptions};
use tokio::sync::watch;

use crate::clock::Clock;
use crate::config::ServeArgs;
use crate::hub::Hub;
use crate::ingest::CountsThrottle;
use crate::relay::Relay;

/// How many events a slow subscriber may fall behind before it has to resync.
const HUB_CAPACITY: usize = 1024;

pub struct State {
    pub config: ServeArgs,
    /// The SMTP listener's limits, TLS and auth file, read once at startup.
    pub smtp: Arc<mailroom_smtp::Config>,
    pub store: Store,
    pub hub: Hub,
    /// Spaces out the `inbox.counts` events of each inbox.
    pub counts: CountsThrottle,
    pub clock: Clock,
    pub shutdown: Shutdown,
    /// The release relay, when `config.toml` has one.
    pub relay: Option<Relay>,
    /// Runs only on `POST /api/messages/{id}/link-check`.
    pub links: LinkChecker,
}

impl State {
    /// Opens the store in the data dir, creating it when missing.
    pub async fn new(config: ServeArgs, clock: Clock) -> anyhow::Result<Arc<Self>> {
        let data_dir = config.resolved_data_dir()?;
        // Before the store opens: a relay without its password refuses to start.
        let relay = config.relay.clone().map(Relay::from_config).transpose()?;
        let options = StoreOptions {
            disk_reserve_bytes: config.disk_reserve,
            ..StoreOptions::default()
        };
        let store = Store::open(&data_dir, options).await?;
        let smtp = Arc::new(crate::smtp_listener::config(&config, &data_dir)?);
        Ok(Arc::new(Self {
            config,
            smtp,
            store,
            hub: Hub::new(HUB_CAPACITY),
            counts: CountsThrottle::default(),
            clock,
            shutdown: Shutdown::default(),
            relay,
            links: LinkChecker::default(),
        }))
    }
}

/// Fires once, on ctrl-c or when a task fails. Listeners stop accepting and drain.
#[derive(Debug)]
pub struct Shutdown(watch::Sender<bool>);

impl Default for Shutdown {
    fn default() -> Self {
        Self(watch::Sender::new(false))
    }
}

impl Shutdown {
    pub fn trigger(&self) {
        self.0.send_replace(true);
    }

    /// Resolves once [`Shutdown::trigger`] ran, also when it ran before the call.
    pub async fn wait(&self) {
        let mut rx = self.0.subscribe();
        // The sender lives in `State`, which outlives every waiter, so this cannot fail.
        let _ = rx.wait_for(|stopped| *stopped).await;
    }
}
