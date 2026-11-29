//! Release (mail model, "Release"): sends a stored message on to the one relay from
//! `config.toml`, after the recipient allowlist, and records the relay's answer on the
//! message. The relay password is read once at startup from a file or the environment. It is
//! never logged, never stored and never part of an API answer.

use std::time::Duration;

use anyhow::Context as _;
use lettre::message::Mailbox;
use lettre::transport::smtp::authentication::{Credentials, Mechanism};
use lettre::{Address, AsyncSmtpTransport, AsyncTransport as _, Tokio1Executor};
use mailroom_api::{Id, RelayInfo, Release, ReleaseRequest, TlsMode};
use mailroom_mail::release::{Rewrite, allowed, rewrite};
use mailroom_store::StoreError;

use crate::config::{RelayAuth, RelayConfig};
use crate::hub::Event;
use crate::state::State;

/// The most recipients one release may have (api.md, Limits).
pub const MAX_RECIPIENTS: usize = 50;

/// The longest subject prefix, in characters.
const MAX_PREFIX_CHARS: usize = 200;

/// How long the whole SMTP conversation with the relay may take, the connect included.
const RELAY_TIMEOUT: Duration = Duration::from_secs(30);

/// The env var a password comes from when the relay has no `password_file`.
pub const PASSWORD_ENV: &str = "MAILROOM_RELAY_PASSWORD";

/// The configured relay with its password.
pub struct Relay {
    config: RelayConfig,
    password: Option<Secret>,
    /// See [`RELAY_TIMEOUT`].
    timeout: Duration,
}

/// A password that never prints.
struct Secret(String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<redacted>")
    }
}

impl std::fmt::Debug for Relay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Relay")
            .field("config", &self.config)
            .field("password", &self.password)
            .finish()
    }
}

impl Relay {
    /// Reads the password from `password_file`, else from `MAILROOM_RELAY_PASSWORD`. A
    /// username needs a password, and a password needs a username.
    pub fn from_config(config: RelayConfig) -> anyhow::Result<Self> {
        let password = match &config.password_file {
            Some(path) => Some(std::fs::read_to_string(path).with_context(|| {
                format!("cannot read the relay password file {}", path.display())
            })?),
            None => std::env::var(PASSWORD_ENV).ok(),
        };
        let password = password
            .map(|password| password.trim_end_matches(['\r', '\n']).to_owned())
            .filter(|password| !password.is_empty())
            .map(Secret);
        match (&config.username, &password) {
            (Some(_), None) => anyhow::bail!(
                "the relay has a username but no password; put it in a file named by \
                 password_file, or set {PASSWORD_ENV}"
            ),
            (None, Some(_)) if config.password_file.is_some() => {
                anyhow::bail!("the relay has a password_file but no username")
            }
            _ => {}
        }
        Ok(Self {
            config,
            password,
            timeout: RELAY_TIMEOUT,
        })
    }

    /// The relay as `GET /api/info` shows it: everything but the password.
    pub fn info(&self) -> RelayInfo {
        let config = &self.config;
        RelayInfo {
            host: config.host.clone(),
            port: config.port(),
            tls: config.tls,
            username: config.username.clone(),
            allowed_recipients: config.allowed_recipients.clone(),
            from: config.from.clone(),
            subject_prefix: config.subject_prefix.clone(),
        }
    }

    fn transport(
        &self,
    ) -> Result<AsyncSmtpTransport<Tokio1Executor>, lettre::transport::smtp::Error> {
        let host = self.config.host.as_str();
        let builder = match self.config.tls {
            TlsMode::None => AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(host),
            TlsMode::Starttls => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(host)?,
            TlsMode::Implicit => AsyncSmtpTransport::<Tokio1Executor>::relay(host)?,
        };
        // lettre applies this to the connect only. `send` limits the rest.
        let builder = builder.port(self.config.port()).timeout(Some(self.timeout));
        let builder = match (&self.config.username, &self.password) {
            (Some(username), Some(password)) => builder
                .credentials(Credentials::new(username.clone(), password.0.clone()))
                .authentication(vec![match self.config.auth {
                    RelayAuth::Plain => Mechanism::Plain,
                    RelayAuth::Login => Mechanism::Login,
                }]),
            _ => builder,
        };
        Ok(builder.build())
    }

    /// One SMTP conversation. Returns whether the relay took the message and its last
    /// reply, or why it could not be reached.
    async fn send(
        &self,
        sender: Option<Address>,
        to: Vec<Address>,
        bytes: &[u8],
    ) -> (bool, String) {
        let envelope = match lettre::address::Envelope::new(sender, to) {
            Ok(envelope) => envelope,
            Err(error) => return (false, error.to_string()),
        };
        let transport = match self.transport() {
            Ok(transport) => transport,
            Err(error) => return (false, error.to_string()),
        };
        // A relay that takes the connection and then says nothing must not hold the request.
        let sent = tokio::time::timeout(self.timeout, transport.send_raw(&envelope, bytes));
        match sent.await {
            Ok(Ok(response)) => {
                let lines: Vec<&str> = response.message().collect();
                (true, format!("{} {}", response.code(), lines.join(" ")))
            }
            Ok(Err(error)) => (false, error.to_string()),
            Err(_) => (
                false,
                format!("the relay did not finish within {:?}", self.timeout),
            ),
        }
    }
}

/// Why a release did not reach the relay.
#[derive(Debug)]
pub enum ReleaseError {
    NotConfigured,
    NotFound,
    Invalid {
        message: String,
        field: &'static str,
    },
    /// These recipients fail the allowlist. Nothing was sent.
    Blocked(Vec<String>),
    Store(StoreError),
}

impl From<StoreError> for ReleaseError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

fn invalid(field: &'static str, message: impl Into<String>) -> ReleaseError {
    ReleaseError::Invalid {
        message: message.into(),
        field,
    }
}

/// Sends a stored message to the relay and records the attempt on it, whatever the relay
/// answers. Recipients default to the envelope recipients. The allowlist is checked before
/// any connection is made.
pub async fn release(
    state: &State,
    id: Id,
    request: ReleaseRequest,
) -> Result<Release, ReleaseError> {
    let relay = state.relay.as_ref().ok_or(ReleaseError::NotConfigured)?;
    let detail = state
        .store
        .detail(id)
        .await?
        .ok_or(ReleaseError::NotFound)?;

    let recipients: Vec<String> = request
        .to
        .unwrap_or_else(|| detail.envelope.rcpt_to.clone())
        .iter()
        .map(|to| to.trim().to_owned())
        .filter(|to| !to.is_empty())
        .collect();
    if recipients.is_empty() {
        return Err(invalid("to", "Name at least one recipient in to."));
    }
    if recipients.len() > MAX_RECIPIENTS {
        return Err(invalid(
            "to",
            format!("A release takes at most {MAX_RECIPIENTS} recipients."),
        ));
    }
    let mut addresses = Vec::with_capacity(recipients.len());
    for recipient in &recipients {
        let address = recipient
            .parse::<Address>()
            .map_err(|_| invalid("to", format!("{recipient:?} is not a mail address.")))?;
        addresses.push(address);
    }
    let blocked: Vec<String> = recipients
        .iter()
        .filter(|to| !allowed(&relay.config.allowed_recipients, to))
        .cloned()
        .collect();
    if !blocked.is_empty() {
        return Err(ReleaseError::Blocked(blocked));
    }

    let from = match request.from.or_else(|| relay.config.from.clone()) {
        Some(from) if !from.trim().is_empty() => {
            if from.chars().any(char::is_control) {
                return Err(invalid("from", "from is one line."));
            }
            let mailbox = from
                .trim()
                .parse::<Mailbox>()
                .map_err(|_| invalid("from", "from is a mail address, or a name and <address>."))?;
            Some(mailbox)
        }
        _ => None,
    };
    let subject_prefix = request
        .subject_prefix
        .or_else(|| relay.config.subject_prefix.clone())
        .map(|prefix| prefix.trim().to_owned())
        .filter(|prefix| !prefix.is_empty());
    if let Some(prefix) = &subject_prefix
        && (prefix.chars().any(char::is_control) || prefix.chars().count() > MAX_PREFIX_CHARS)
    {
        return Err(invalid(
            "subject_prefix",
            "subject_prefix is one line of at most 200 characters.",
        ));
    }

    let raw = state.store.raw(id).await?.ok_or(ReleaseError::NotFound)?;
    let from_header = from.as_ref().map(ToString::to_string);
    let bytes = rewrite(
        &raw,
        Rewrite {
            from: from_header.as_deref(),
            subject_prefix: subject_prefix.as_deref(),
        },
    );
    // The envelope sender follows a From override, else the original sender.
    let sender = match &from {
        Some(mailbox) => Some(mailbox.email.clone()),
        None => detail
            .envelope
            .mail_from
            .parse::<Address>()
            .ok()
            .or_else(|| detail.summary.from.as_ref()?.address.parse().ok()),
    };
    let (ok, reply) = relay.send(sender, addresses, &bytes).await;
    let host = &relay.config.host;
    match ok {
        true => tracing::info!(
            "released {id} to {} recipients via {host}: {reply}",
            recipients.len()
        ),
        false => tracing::warn!("release of {id} via {host} failed: {reply}"),
    }

    let release = Release {
        id: Id::from_ulid(ulid::Ulid::generate()),
        at: state.clock.now(),
        to: recipients,
        from: from_header,
        subject_prefix,
        ok,
        reply,
    };
    if state.store.record_release(id, release.clone()).await? {
        state.hub.publish(Event::MessageReleased {
            id,
            release_id: release.id,
            ok,
        });
    }
    Ok(release)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_relay_that_stays_silent_is_given_up_on() {
        // Takes the connection and never sends its greeting.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let silent = tokio::spawn(async move {
            let held = listener.accept().await;
            std::future::pending::<()>().await;
            drop(held);
        });
        let relay = Relay {
            config: RelayConfig {
                host: addr.ip().to_string(),
                port: Some(addr.port()),
                tls: TlsMode::None,
                auth: RelayAuth::Plain,
                username: None,
                password_file: None,
                allowed_recipients: Vec::new(),
                from: None,
                subject_prefix: None,
            },
            password: None,
            timeout: Duration::from_millis(200),
        };
        let to = vec!["qa@example.test".parse().unwrap()];
        let sending = relay.send(None, to, b"Subject: x\r\n\r\nx\r\n");
        let (ok, reply) = tokio::time::timeout(Duration::from_secs(10), sending)
            .await
            .expect("the send gives up");
        assert_eq!(
            (ok, reply.as_str()),
            (false, "the relay did not finish within 200ms")
        );
        silent.abort();
    }
}
