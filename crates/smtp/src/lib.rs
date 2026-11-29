//! The SMTP server side of one connection: ESMTP with SIZE, 8BITMIME, SMTPUTF8, PIPELINING,
//! STARTTLS or implicit TLS, and AUTH PLAIN, LOGIN and CRAM-MD5. [`serve`] runs a session on
//! any byte stream and hands each complete message to a [`Handler`]. It answers 250 only
//! after the handler has stored the message, and knows nothing about where that is.
//!
//! Without an [`AuthFile`] any username and password is accepted, and the username only
//! names the inbox. With one, mail needs a login that matches an entry, and PLAIN and LOGIN
//! need TLS unless [`Config::auth_allow_insecure`] is set. [`Chaos`] makes MAIL FROM, RCPT TO
//! or AUTH fail on purpose for the session's inbox.
//!
//! A session ends at once when the client speaks HTTP, and after [`MAX_FAILED_LOGINS`] wrong
//! logins.

mod auth;
mod chaos;
mod connection;
mod tls;

use std::future::Future;
use std::io;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use tokio::io::{AsyncRead, AsyncWrite};

use auth::Attempt;
pub use auth::{AuthFile, AuthFileError};
pub use chaos::{Chaos, Dice, Trigger};
use connection::{Connection, Data, Line};
pub use tls::{SelfSigned, Tls, TlsAcceptor, acceptor, self_signed};

/// Wrong logins one session may make against an auth file. The one that reaches the count
/// is answered 421 and the connection closes.
pub const MAX_FAILED_LOGINS: u32 = 10;

/// Limits and names of a listener.
#[derive(Debug, Clone)]
pub struct Config {
    /// The name in the greeting and the EHLO reply.
    pub hostname: String,
    /// Largest message accepted, in bytes. Announced as SIZE.
    pub max_message_size: u64,
    /// Most recipients of one message.
    pub max_recipients: usize,
    /// How long the server waits for the client before it closes the connection.
    pub idle_timeout: Duration,
    pub tls: Tls,
    /// The auth file. Without one, every username and password passes.
    pub auth: Option<Arc<AuthFile>>,
    /// Lets PLAIN and LOGIN send auth file passwords over a connection without TLS.
    pub auth_allow_insecure: bool,
    /// Rolls for the chaos triggers.
    pub dice: Arc<Dice>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            hostname: "mailroom".to_owned(),
            max_message_size: 25 * 1024 * 1024,
            max_recipients: 100,
            idle_timeout: Duration::from_secs(300),
            tls: Tls::None,
            auth: None,
            auth_allow_insecure: false,
            dice: Arc::default(),
        }
    }
}

/// One message as the session received it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delivery {
    /// The envelope sender, empty for the null sender `<>`.
    pub mail_from: String,
    pub rcpt_to: Vec<String>,
    /// The AUTH username, when the client authenticated.
    pub username: Option<String>,
    /// The name that picks the inbox: the one the auth file entry gives, else the AUTH
    /// username. `None` without AUTH.
    pub inbox: Option<String>,
    /// The name the client gave with HELO or EHLO.
    pub helo: Option<String>,
    /// The message exactly as sent, dot-stuffing removed.
    pub data: Vec<u8>,
}

/// Why a message was not stored. Each is a temporary failure, so the sender retries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejection {
    /// Free disk is below the reserve: 452.
    InsufficientStorage,
    /// The ingest queue is full: 452.
    Busy,
    /// Storing failed: 451.
    Failed,
}

/// Takes the messages of a session.
pub trait Handler {
    /// Stores one message and returns its id for the 250 reply. The session answers only
    /// after this returns, so an acknowledged message is a stored one.
    fn deliver(&self, delivery: Delivery)
    -> impl Future<Output = Result<String, Rejection>> + Send;

    /// The chaos triggers of the inbox a session sends to, named as in [`Delivery::inbox`].
    /// Asked at every MAIL FROM, RCPT TO and AUTH, so a change applies at once.
    fn chaos(&self, inbox: Option<&str>) -> Chaos {
        let _ = inbox;
        Chaos::default()
    }
}

/// Runs one SMTP session until the client quits, disconnects or goes idle.
pub async fn serve<S>(stream: S, config: &Config, handler: &impl Handler) -> io::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut session = Session {
        connection: Connection::new(stream, config.idle_timeout),
        config,
        secure: false,
        helo: None,
        username: None,
        inbox: None,
        failed_logins: 0,
        mail_from: None,
        rcpt_to: Vec::new(),
        size_hint: 0,
    };
    if let Tls::Implicit(acceptor) = &config.tls {
        session.connection.start_tls(acceptor).await?;
        session.secure = true;
    }
    session
        .connection
        .reply(&format!("220 {} ESMTP Mailroom", config.hostname));
    let result = session.run(handler).await;
    // Whatever ended the session, the client gets the replies written so far.
    let closed = session.connection.close().await;
    result.and(closed)
}

struct Session<'a, S> {
    connection: Connection<S>,
    config: &'a Config,
    /// The connection is inside TLS.
    secure: bool,
    helo: Option<String>,
    username: Option<String>,
    /// See [`Delivery::inbox`].
    inbox: Option<String>,
    /// Logins the auth file refused in this session.
    failed_logins: u32,
    mail_from: Option<String>,
    rcpt_to: Vec<String>,
    /// The SIZE the client announced with MAIL FROM, to size the DATA buffer.
    size_hint: usize,
}

impl<S: AsyncRead + AsyncWrite + Unpin> Session<'_, S> {
    async fn run(&mut self, handler: &impl Handler) -> io::Result<()> {
        loop {
            let line = match self.connection.read_line().await? {
                Line::Text(line) => line,
                Line::Closed => return Ok(()),
                Line::TooLong => {
                    self.connection.reply("500 5.5.2 Line too long");
                    return Ok(());
                }
                Line::Idle => {
                    self.connection
                        .reply("421 4.4.2 Idle for too long, closing");
                    return Ok(());
                }
            };
            let (verb, args) = split_verb(&line);
            match verb.to_ascii_uppercase().as_str() {
                "EHLO" => self.ehlo(args),
                "HELO" => {
                    self.greeted(args);
                    self.connection
                        .reply(&format!("250 {}", self.config.hostname));
                }
                "MAIL" => self.mail(args, handler),
                "RCPT" => self.rcpt(args, handler),
                "DATA" => {
                    if !self.data(handler).await? {
                        return Ok(());
                    }
                }
                "AUTH" => {
                    if !self.auth(args, handler).await? {
                        return Ok(());
                    }
                }
                "STARTTLS" => self.start_tls(args).await?,
                "RSET" => {
                    self.reset();
                    self.connection.reply("250 2.0.0 Ok");
                }
                "NOOP" => self.connection.reply("250 2.0.0 Ok"),
                "VRFY" => self
                    .connection
                    .reply("252 2.1.5 Send some mail, I will try"),
                "QUIT" => {
                    self.connection.reply("221 2.0.0 Bye");
                    return Ok(());
                }
                // A web page can post to this port, and the lines of its body would run as
                // commands. The request line comes first, so the session ends there.
                "GET" | "POST" | "PUT" | "HEAD" | "OPTIONS" | "PATCH" | "DELETE" | "CONNECT"
                | "TRACE" => {
                    self.connection
                        .reply("554 5.5.1 This is SMTP, not HTTP, closing");
                    return Ok(());
                }
                _ => self.connection.reply("500 5.5.2 Unrecognized command"),
            }
        }
    }

    fn greeted(&mut self, name: &str) {
        self.helo = Some(name.trim().to_owned()).filter(|name| !name.is_empty());
        self.reset();
    }

    fn reset(&mut self) {
        self.mail_from = None;
        self.rcpt_to.clear();
        self.size_hint = 0;
    }

    fn ehlo(&mut self, args: &str) {
        self.greeted(args);
        let mut lines = vec![
            self.config.hostname.clone(),
            format!("SIZE {}", self.config.max_message_size),
            "8BITMIME".to_owned(),
            "SMTPUTF8".to_owned(),
            "PIPELINING".to_owned(),
            "ENHANCEDSTATUSCODES".to_owned(),
        ];
        if matches!(self.config.tls, Tls::StartTls(_)) && !self.secure {
            lines.push("STARTTLS".to_owned());
        }
        let mechanisms: Vec<&str> = [Mechanism::Plain, Mechanism::Login, Mechanism::CramMd5]
            .into_iter()
            .filter(|mechanism| self.offers(*mechanism).is_ok())
            .map(Mechanism::name)
            .collect();
        if !mechanisms.is_empty() {
            lines.push(format!("AUTH {}", mechanisms.join(" ")));
        }
        let last = lines.len() - 1;
        for (index, line) in lines.iter().enumerate() {
            let separator = if index == last { ' ' } else { '-' };
            self.connection.reply(&format!("250{separator}{line}"));
        }
    }

    /// Upgrades the connection with STARTTLS. The session starts over, as RFC 3207 asks: the
    /// client says EHLO again and sees what the encrypted connection offers.
    async fn start_tls(&mut self, args: &str) -> io::Result<()> {
        let config = self.config;
        let Tls::StartTls(acceptor) = &config.tls else {
            self.connection.reply("502 5.5.1 STARTTLS is not offered");
            return Ok(());
        };
        if self.secure {
            self.connection.reply("503 5.5.1 TLS is already active");
            return Ok(());
        }
        if !args.is_empty() {
            self.connection
                .reply("501 5.5.4 STARTTLS takes no parameter");
            return Ok(());
        }
        self.connection.reply("220 2.0.0 Ready to start TLS");
        self.connection.start_tls(acceptor).await?;
        self.secure = true;
        self.helo = None;
        self.username = None;
        self.inbox = None;
        self.reset();
        Ok(())
    }

    /// Whether AUTH with this mechanism can work on this connection, else the reply.
    fn offers(&self, mechanism: Mechanism) -> Result<(), &'static str> {
        let Some(file) = &self.config.auth else {
            return Ok(());
        };
        match mechanism {
            Mechanism::Plain | Mechanism::Login => {
                if self.secure || self.config.auth_allow_insecure {
                    Ok(())
                } else {
                    Err("538 5.7.11 This mechanism needs TLS first")
                }
            }
            Mechanism::CramMd5 if file.has_plain() => Ok(()),
            Mechanism::CramMd5 => Err("504 5.5.4 Unrecognized authentication type"),
        }
    }

    /// The reply of a chaos trigger of this session's inbox, when it fires.
    fn chaos(
        &self,
        handler: &impl Handler,
        inbox: Option<&str>,
        pick: fn(Chaos) -> Option<Trigger>,
    ) -> Option<String> {
        let trigger = pick(handler.chaos(inbox))?;
        self.config
            .dice
            .fires(trigger.probability)
            .then(|| trigger.reply())
    }

    fn mail(&mut self, args: &str, handler: &impl Handler) {
        if self.mail_from.is_some() {
            return self.connection.reply("503 5.5.1 Sender already given");
        }
        if self.config.auth.is_some() && self.username.is_none() {
            return self.connection.reply("530 5.7.0 Authentication required");
        }
        let Some((address, params)) = path(args, "FROM") else {
            return self
                .connection
                .reply("501 5.5.4 Syntax: MAIL FROM:<address>");
        };
        let size = params
            .split_ascii_whitespace()
            .find_map(|param| {
                param
                    .split_once('=')
                    .filter(|(key, _)| key.eq_ignore_ascii_case("SIZE"))
            })
            .and_then(|(_, size)| size.parse::<u64>().ok());
        if size.is_some_and(|size| size > self.config.max_message_size) {
            return self.connection.reply(&self.too_large());
        }
        if let Some(reply) = self.chaos(handler, self.inbox.as_deref(), |chaos| chaos.mail_from) {
            return self.connection.reply(&reply);
        }
        self.size_hint = size.unwrap_or(0) as usize;
        self.mail_from = Some(address);
        self.connection.reply("250 2.1.0 Ok");
    }

    fn rcpt(&mut self, args: &str, handler: &impl Handler) {
        if self.mail_from.is_none() {
            return self.connection.reply("503 5.5.1 Need MAIL before RCPT");
        }
        let Some((address, _)) = path(args, "TO").filter(|(address, _)| !address.is_empty()) else {
            return self.connection.reply("501 5.5.4 Syntax: RCPT TO:<address>");
        };
        if self.rcpt_to.len() >= self.config.max_recipients {
            return self.connection.reply("452 4.5.3 Too many recipients");
        }
        if let Some(reply) = self.chaos(handler, self.inbox.as_deref(), |chaos| chaos.rcpt_to) {
            return self.connection.reply(&reply);
        }
        self.rcpt_to.push(address);
        self.connection.reply("250 2.1.5 Ok");
    }

    /// Returns false when the connection closed inside the message.
    async fn data(&mut self, handler: &impl Handler) -> io::Result<bool> {
        let Some(mail_from) = self.mail_from.clone().filter(|_| !self.rcpt_to.is_empty()) else {
            self.connection
                .reply("503 5.5.1 Need MAIL and RCPT before DATA");
            return Ok(true);
        };
        self.connection.reply("354 End data with <CR><LF>.<CR><LF>");
        let max = usize::try_from(self.config.max_message_size).unwrap_or(usize::MAX);
        let data = self.connection.read_data(max, self.size_hint).await?;
        let rcpt_to = std::mem::take(&mut self.rcpt_to);
        self.reset();
        let data = match data {
            Data::Message(data) => data,
            Data::TooLarge => {
                self.connection.reply(&self.too_large());
                return Ok(true);
            }
            Data::Closed => return Ok(false),
            Data::Idle => {
                self.connection
                    .reply("421 4.4.2 Idle for too long, closing");
                return Ok(false);
            }
        };
        let delivery = Delivery {
            mail_from,
            rcpt_to,
            username: self.username.clone(),
            inbox: self.inbox.clone(),
            helo: self.helo.clone(),
            data,
        };
        let reply = match handler.deliver(delivery).await {
            Ok(id) => format!("250 2.0.0 Ok: queued as {id}"),
            Err(Rejection::InsufficientStorage) => {
                "452 4.3.1 Insufficient system storage, try again later".to_owned()
            }
            Err(Rejection::Busy) => "452 4.3.2 Too busy to take the message, try again".to_owned(),
            Err(Rejection::Failed) => "451 4.3.0 Could not store the message".to_owned(),
        };
        self.connection.reply(&reply);
        Ok(true)
    }

    fn too_large(&self) -> String {
        format!(
            "552 5.3.4 Message is larger than the limit of {} bytes",
            self.config.max_message_size
        )
    }

    /// AUTH PLAIN, LOGIN and CRAM-MD5. Without an auth file every username and password
    /// passes and the username names the inbox. Returns false when the connection closed
    /// inside the exchange, or has to close after too many wrong logins.
    async fn auth(&mut self, args: &str, handler: &impl Handler) -> io::Result<bool> {
        if self.username.is_some() {
            self.connection.reply("503 5.5.1 Already authenticated");
            return Ok(true);
        }
        if self.mail_from.is_some() {
            self.connection
                .reply("503 5.5.1 No AUTH during a mail transaction");
            return Ok(true);
        }
        let (mechanism, initial) = split_verb(args);
        let Some(mechanism) = Mechanism::parse(mechanism) else {
            self.connection
                .reply("504 5.5.4 Unrecognized authentication type");
            return Ok(true);
        };
        if let Err(reply) = self.offers(mechanism) {
            self.connection.reply(reply);
            return Ok(true);
        }
        let attempt = match mechanism {
            Mechanism::Plain => {
                let Some(response) = self.response(initial, "").await? else {
                    return Ok(false);
                };
                // authzid NUL authcid NUL password
                decode(&response).and_then(|plain| {
                    let mut fields = plain.split('\0').skip(1);
                    Some(Attempt::Password {
                        username: fields.next()?.to_owned(),
                        password: fields.next()?.to_owned(),
                    })
                })
            }
            Mechanism::Login => {
                let Some(username) = self.response(initial, "VXNlcm5hbWU6").await? else {
                    return Ok(false);
                };
                let Some(password) = self.response("", "UGFzc3dvcmQ6").await? else {
                    return Ok(false);
                };
                decode(&username)
                    .zip(decode(&password))
                    .map(|(username, password)| Attempt::Password { username, password })
            }
            Mechanism::CramMd5 => {
                if !initial.is_empty() {
                    self.connection
                        .reply("501 5.5.4 CRAM-MD5 takes no initial response");
                    return Ok(true);
                }
                let challenge = format!(
                    "<{}.{}@{}>",
                    fastrand::u64(..),
                    fastrand::u32(..),
                    self.config.hostname
                );
                let Some(response) = self.response("", &BASE64.encode(&challenge)).await? else {
                    return Ok(false);
                };
                // The username, a space, the digest in hex. A username may hold spaces.
                decode(&response).and_then(|response| {
                    let (username, digest) = response.rsplit_once(' ')?;
                    Some(Attempt::Cram {
                        username: username.to_owned(),
                        challenge,
                        digest: digest.to_owned(),
                    })
                })
            }
        };
        let Some(attempt) = attempt else {
            self.connection
                .reply("501 5.5.2 Cannot decode the response");
            return Ok(true);
        };
        let username = attempt.username().to_owned();
        let inbox = match &self.config.auth {
            None => Some(None),
            Some(file) => {
                // A bcrypt check takes tens of milliseconds: off the async threads.
                let file = Arc::clone(file);
                tokio::task::spawn_blocking(move || file.check(&attempt))
                    .await
                    .map_err(io::Error::other)?
            }
        };
        let Some(inbox) = inbox else {
            self.failed_logins += 1;
            if self.failed_logins >= MAX_FAILED_LOGINS {
                self.connection
                    .reply("421 4.7.0 Too many failed logins, closing");
                return Ok(false);
            }
            self.connection
                .reply("535 5.7.8 Authentication credentials invalid");
            return Ok(true);
        };
        let inbox = inbox.unwrap_or_else(|| username.clone());
        if let Some(reply) = self.chaos(handler, Some(&inbox), |chaos| chaos.auth) {
            self.connection.reply(&reply);
            return Ok(true);
        }
        self.username = Some(username);
        self.inbox = Some(inbox);
        self.connection.reply("235 2.7.0 Authentication successful");
        Ok(true)
    }

    /// The client's answer to a challenge: the initial response when it sent one, else the
    /// next line. `None` when the connection closed.
    async fn response(&mut self, initial: &str, challenge: &str) -> io::Result<Option<String>> {
        if !initial.is_empty() {
            return Ok(Some(initial.to_owned()));
        }
        self.connection.reply(&format!("334 {challenge}"));
        match self.connection.read_line().await? {
            Line::Text(line) => Ok(Some(line)),
            _ => Ok(None),
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Mechanism {
    Plain,
    Login,
    CramMd5,
}

impl Mechanism {
    fn parse(name: &str) -> Option<Self> {
        match name.to_ascii_uppercase().as_str() {
            "PLAIN" => Some(Self::Plain),
            "LOGIN" => Some(Self::Login),
            "CRAM-MD5" => Some(Self::CramMd5),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Plain => "PLAIN",
            Self::Login => "LOGIN",
            Self::CramMd5 => "CRAM-MD5",
        }
    }
}

/// Splits a line into its first word and the rest.
fn split_verb(line: &str) -> (&str, &str) {
    let line = line.trim();
    line.split_once(' ')
        .map_or((line, ""), |(verb, rest)| (verb, rest.trim_start()))
}

/// Reads `FROM:<address> params` or `TO:<address> params`. `None` when the keyword is
/// missing. Angle brackets are optional, and the address is taken as written.
fn path<'a>(args: &'a str, keyword: &str) -> Option<(String, &'a str)> {
    let (head, rest) = args.split_once(':')?;
    if !head.trim().eq_ignore_ascii_case(keyword) {
        return None;
    }
    let rest = rest.trim_start();
    let (address, params) = match rest.strip_prefix('<') {
        Some(bracketed) => bracketed.split_once('>')?,
        None => rest.split_once(' ').unwrap_or((rest, "")),
    };
    Some((address.trim().to_owned(), params))
}

/// A base64 AUTH response as text. `=` alone is an empty response.
fn decode(response: &str) -> Option<String> {
    let response = response.trim();
    if response == "=" {
        return Some(String::new());
    }
    String::from_utf8(BASE64.decode(response).ok()?).ok()
}

#[cfg(test)]
mod tests;
