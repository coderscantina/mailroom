//! The SMTP listener: accepts connections, runs `mailroom-smtp` sessions and commits each
//! message through the store, then publishes it on the hub. A session answers 250 only
//! after the commit. [`config`] reads the auth file and the TLS certificate at startup.

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context as _;
use mailroom_api::InboxName;
use mailroom_smtp::{AuthFile, Chaos, Delivery, Dice, Handler, Rejection, Tls, Trigger};
use mailroom_store::{Envelope, IngestedMessage, StoreError};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;

use crate::config::{ServeArgs, SmtpTls};
use crate::ingest::ingest;
use crate::state::State;

/// Sessions served at once. One more is turned away with 421.
const MAX_SESSIONS: usize = 256;

/// Where the self-signed certificate and its key live in the data dir.
const SELF_SIGNED_DIR: &str = "tls";
const SELF_SIGNED_CERT: &str = "smtp-cert.pem";
const SELF_SIGNED_KEY: &str = "smtp-key.pem";

/// The seed of the chaos dice in a `dev-clock` build, so a test of a trigger below 100
/// percent sees the same failures on every run.
#[cfg(feature = "dev-clock")]
const CHAOS_SEED: u64 = 7;

/// The listener's settings: the limits, the auth file and the TLS certificate. Fails with a
/// message that names the file and what is wrong with it, and never quotes a secret.
pub fn config(args: &ServeArgs, data_dir: &Path) -> anyhow::Result<mailroom_smtp::Config> {
    let tls = tls(args, data_dir)?;
    let auth = match &args.smtp_auth_file {
        Some(path) => Some(Arc::new(auth_file(path)?)),
        None => None,
    };
    if let Some(file) = &auth
        && matches!(tls, Tls::None)
        && !args.smtp_auth_allow_insecure
        && !file.has_plain()
    {
        anyhow::bail!(
            "the SMTP auth file needs TLS: AUTH PLAIN and LOGIN take its passwords only inside TLS.              Add --smtp-tls starttls, or --smtp-auth-allow-insecure to send them in plain text"
        );
    }
    #[cfg(feature = "dev-clock")]
    let dice = Dice::seeded(CHAOS_SEED);
    #[cfg(not(feature = "dev-clock"))]
    let dice = Dice::default();
    Ok(mailroom_smtp::Config {
        max_message_size: args.max_message_size,
        max_recipients: args.max_recipients,
        tls,
        auth,
        auth_allow_insecure: args.smtp_auth_allow_insecure,
        dice: Arc::new(dice),
        ..mailroom_smtp::Config::default()
    })
}

fn auth_file(path: &Path) -> anyhow::Result<AuthFile> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("cannot read the SMTP auth file {}", path.display()))?;
    let file = AuthFile::parse(&text)
        .with_context(|| format!("in the SMTP auth file {}", path.display()))?;
    if file.is_empty() {
        anyhow::bail!(
            "the SMTP auth file {} has no entries, so nobody could send.              Add lines like `shop:<hash from htpasswd -nB>`",
            path.display()
        );
    }
    Ok(file)
}

/// The certificate from `--smtp-tls-cert` and `--smtp-tls-key`, else a self-signed one that
/// is made in the data dir on first use and read from there afterwards.
fn tls(args: &ServeArgs, data_dir: &Path) -> anyhow::Result<Tls> {
    let given = match (&args.smtp_tls_cert, &args.smtp_tls_key) {
        (Some(cert), Some(key)) => Some((cert.clone(), key.clone())),
        (None, None) => None,
        _ => anyhow::bail!("--smtp-tls-cert and --smtp-tls-key go together"),
    };
    if args.smtp_tls == SmtpTls::None {
        if given.is_some() {
            anyhow::bail!(
                "--smtp-tls-cert has no effect without --smtp-tls starttls or --smtp-tls implicit"
            );
        }
        return Ok(Tls::None);
    }
    let (cert, key) = match given {
        Some(paths) => paths,
        None => self_signed(args, data_dir)?,
    };
    let read = |path: &Path| {
        std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))
    };
    let acceptor = mailroom_smtp::acceptor(&read(&cert)?, &read(&key)?).with_context(|| {
        format!(
            "SMTP TLS cannot use {} with {}",
            cert.display(),
            key.display()
        )
    })?;
    Ok(match args.smtp_tls {
        SmtpTls::Implicit => Tls::Implicit(acceptor),
        _ => Tls::StartTls(acceptor),
    })
}

/// The paths of the self-signed certificate and key, made now when one of them is missing.
/// The key is written for the owner only.
fn self_signed(
    args: &ServeArgs,
    data_dir: &Path,
) -> anyhow::Result<(std::path::PathBuf, std::path::PathBuf)> {
    let dir = data_dir.join(SELF_SIGNED_DIR);
    let (cert, key) = (dir.join(SELF_SIGNED_CERT), dir.join(SELF_SIGNED_KEY));
    if !(cert.is_file() && key.is_file()) {
        let ip = args.smtp_bind.ip();
        let mut names = vec![
            "localhost".to_owned(),
            "127.0.0.1".to_owned(),
            "::1".to_owned(),
        ];
        if !ip.is_loopback() && !ip.is_unspecified() {
            names.push(ip.to_string());
        }
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let made = mailroom_smtp::self_signed(&names)?;
        std::fs::create_dir_all(&dir)
            .with_context(|| format!("cannot create {}", dir.display()))?;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options
            .open(&key)
            .with_context(|| format!("cannot write {}", key.display()))?;
        std::io::Write::write_all(&mut file, made.key_pem.as_bytes())?;
        std::fs::write(&cert, made.cert_pem)
            .with_context(|| format!("cannot write {}", cert.display()))?;
        tracing::info!(
            "made a self-signed certificate for SMTP TLS: {}",
            cert.display()
        );
    }
    Ok((cert, key))
}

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
    let config = Arc::clone(&state.smtp);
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
    /// Routes the message per decision 0004: the auth file entry or the AUTH username names
    /// the inbox, `default` without one. The store lets an `X-Inbox` header win over both.
    async fn deliver(&self, delivery: Delivery) -> Result<String, Rejection> {
        let inbox = session_inbox(delivery.inbox.as_deref());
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

    /// The chaos triggers of the session's inbox, from the store's memory.
    fn chaos(&self, inbox: Option<&str>) -> Chaos {
        let settings = self.state.store.chaos(&session_inbox(inbox));
        let trigger = |trigger: Option<mailroom_api::ChaosTrigger>| {
            trigger.map(|trigger| Trigger {
                code: trigger.code,
                probability: trigger.probability,
            })
        };
        Chaos {
            mail_from: trigger(settings.mail_from),
            rcpt_to: trigger(settings.rcpt_to),
            auth: trigger(settings.auth),
        }
    }
}

/// The inbox of a session: the name its login gave, `default` without one or when the name
/// normalizes to nothing.
fn session_inbox(name: Option<&str>) -> InboxName {
    name.and_then(InboxName::normalize)
        .unwrap_or_else(InboxName::default_inbox)
}
