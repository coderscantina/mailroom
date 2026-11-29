//! A server on a random port and a real SMTP client (lettre) for the integration tests.
#![allow(dead_code)]

use std::net::SocketAddr;
use std::sync::Arc;

use clap::Parser as _;
use jiff::tz::TimeZone;
use lettre::transport::smtp::authentication::{Credentials, Mechanism};
use lettre::{AsyncSmtpTransport, AsyncTransport as _, Tokio1Executor};
use mailroom_api::{Id, InboxName, MessageSummary};
use mailroom_server::clock::Clock;
use mailroom_server::config::{Cli, Command};
use mailroom_server::smtp_listener;
use mailroom_server::state::State;
use mailroom_store::Search;
use tokio::net::TcpListener;

pub type Mailer = AsyncSmtpTransport<Tokio1Executor>;

pub struct Server {
    pub state: Arc<State>,
    pub smtp: SocketAddr,
    _dir: tempfile::TempDir,
}

impl Server {
    /// Starts SMTP on a free port with a fresh data dir. `flags` are extra `serve` flags.
    pub async fn start(clock: Clock, flags: &[&str]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().to_string_lossy().into_owned();
        let mut args = vec!["mailroom", "serve", "--data-dir", &data_dir];
        if !flags.contains(&"--disk-reserve") {
            // The reserve is off so the tests do not depend on the machine's free disk.
            args.extend(["--disk-reserve", "0"]);
        }
        args.extend(flags);
        let Command::Serve(args) = Cli::try_parse_from(args).unwrap().command else {
            unreachable!("parsed serve")
        };
        let state = State::new(args, clock).await.unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let smtp = listener.local_addr().unwrap();
        tokio::spawn(smtp_listener::serve(listener, Arc::clone(&state)));
        Self {
            state,
            smtp,
            _dir: dir,
        }
    }

    /// A client without AUTH, or with a username and the mechanism to send it with.
    pub fn mailer(&self, auth: Option<(&str, Mechanism)>) -> Mailer {
        mailer(self.smtp, auth)
    }

    /// Every stored message, newest first.
    pub async fn messages(&self, inbox: Option<&str>) -> Vec<MessageSummary> {
        let inbox = inbox.map(|name| InboxName::normalize(name).unwrap());
        let search = Search {
            q: String::new(),
            tz: TimeZone::UTC,
            now: self.state.clock.now(),
        };
        let page = self
            .state
            .store
            .messages(inbox.as_ref(), &search, None, 500)
            .await
            .unwrap();
        assert!(page.next_cursor.is_none(), "more than one page");
        page.items
    }
}

pub fn mailer(smtp: SocketAddr, auth: Option<(&str, Mechanism)>) -> Mailer {
    let builder = Mailer::builder_dangerous(smtp.ip().to_string()).port(smtp.port());
    match auth {
        Some((username, mechanism)) => builder
            .credentials(Credentials::new(
                username.to_owned(),
                "any password".to_owned(),
            ))
            .authentication(vec![mechanism])
            .build(),
        None => builder.build(),
    }
}

/// Sends raw bytes and returns the id from the server's `250 ... queued as <id>` reply.
pub async fn send(mailer: &Mailer, from: &str, to: &[&str], raw: &[u8]) -> Result<Id, String> {
    let envelope = lettre::address::Envelope::new(
        Some(from.parse().map_err(|e| format!("{from}: {e}"))?),
        to.iter()
            .map(|to| to.parse().map_err(|e| format!("{to}: {e}")))
            .collect::<Result<_, _>>()?,
    )
    .map_err(|e| e.to_string())?;
    let response = mailer
        .send_raw(&envelope, raw)
        .await
        .map_err(|e| e.to_string())?;
    let reply = response.message().collect::<Vec<_>>().join(" ");
    let id = reply.rsplit(' ').next().unwrap_or_default();
    id.parse().map_err(|_| format!("no id in {reply:?}"))
}

/// A short message with this subject and extra header lines.
pub fn eml(subject: &str, headers: &[&str]) -> Vec<u8> {
    let mut lines = vec![
        "From: App <app@example.test>".to_owned(),
        "To: user@example.test".to_owned(),
        format!("Subject: {subject}"),
    ];
    lines.extend(headers.iter().map(|header| (*header).to_owned()));
    format!("{}\r\n\r\nHello\r\n", lines.join("\r\n")).into_bytes()
}
