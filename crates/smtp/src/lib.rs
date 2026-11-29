//! The SMTP server side of one connection: ESMTP with SIZE, 8BITMIME, SMTPUTF8, PIPELINING
//! and AUTH PLAIN and LOGIN. [`serve`] runs a session on any byte stream and hands each
//! complete message to a [`Handler`]. It answers 250 only after the handler has stored the
//! message, and knows nothing about where that is.
//!
//! Any username and password is accepted: the username only names the inbox. The auth file,
//! TLS and chaos come with milestone 07.

mod connection;

use std::future::Future;
use std::io;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use tokio::io::{AsyncRead, AsyncWrite};

use connection::{Connection, Data, Line};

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
}

impl Default for Config {
    fn default() -> Self {
        Self {
            hostname: "mailroom".to_owned(),
            max_message_size: 25 * 1024 * 1024,
            max_recipients: 100,
            idle_timeout: Duration::from_secs(300),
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
}

/// Runs one SMTP session until the client quits, disconnects or goes idle.
pub async fn serve<S>(stream: S, config: &Config, handler: &impl Handler) -> io::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut session = Session {
        connection: Connection::new(stream, config.idle_timeout),
        config,
        helo: None,
        username: None,
        mail_from: None,
        rcpt_to: Vec::new(),
        size_hint: 0,
    };
    session
        .connection
        .reply(&format!("220 {} ESMTP Mailroom", config.hostname));
    let result = session.run(handler).await;
    // Whatever ended the session, the client gets the replies written so far.
    let flushed = session.connection.flush().await;
    result.and(flushed)
}

struct Session<'a, S> {
    connection: Connection<S>,
    config: &'a Config,
    helo: Option<String>,
    username: Option<String>,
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
                "MAIL" => self.mail(args),
                "RCPT" => self.rcpt(args),
                "DATA" => {
                    if !self.data(handler).await? {
                        return Ok(());
                    }
                }
                "AUTH" => {
                    if !self.auth(args).await? {
                        return Ok(());
                    }
                }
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
        let lines = [
            self.config.hostname.clone(),
            format!("SIZE {}", self.config.max_message_size),
            "8BITMIME".to_owned(),
            "SMTPUTF8".to_owned(),
            "PIPELINING".to_owned(),
            "ENHANCEDSTATUSCODES".to_owned(),
            "AUTH PLAIN LOGIN".to_owned(),
        ];
        let last = lines.len() - 1;
        for (index, line) in lines.iter().enumerate() {
            let separator = if index == last { ' ' } else { '-' };
            self.connection.reply(&format!("250{separator}{line}"));
        }
    }

    fn mail(&mut self, args: &str) {
        if self.mail_from.is_some() {
            return self.connection.reply("503 5.5.1 Sender already given");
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
        self.size_hint = size.unwrap_or(0) as usize;
        self.mail_from = Some(address);
        self.connection.reply("250 2.1.0 Ok");
    }

    fn rcpt(&mut self, args: &str) {
        if self.mail_from.is_none() {
            return self.connection.reply("503 5.5.1 Need MAIL before RCPT");
        }
        let Some((address, _)) = path(args, "TO").filter(|(address, _)| !address.is_empty()) else {
            return self.connection.reply("501 5.5.4 Syntax: RCPT TO:<address>");
        };
        if self.rcpt_to.len() >= self.config.max_recipients {
            return self.connection.reply("452 4.5.3 Too many recipients");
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

    /// AUTH PLAIN and LOGIN. Every username and password passes, and the username names the
    /// inbox. Returns false when the connection closed inside the exchange.
    async fn auth(&mut self, args: &str) -> io::Result<bool> {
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
        let username = match mechanism.to_ascii_uppercase().as_str() {
            "PLAIN" => {
                let Some(response) = self.response(initial, "").await? else {
                    return Ok(false);
                };
                // authzid NUL authcid NUL password
                decode(&response).and_then(|plain| plain.split('\0').nth(1).map(str::to_owned))
            }
            "LOGIN" => {
                let Some(username) = self.response(initial, "VXNlcm5hbWU6").await? else {
                    return Ok(false);
                };
                let Some(password) = self.response("", "UGFzc3dvcmQ6").await? else {
                    return Ok(false);
                };
                decode(&password).and(decode(&username))
            }
            _ => {
                self.connection
                    .reply("504 5.5.4 Unrecognized authentication type");
                return Ok(true);
            }
        };
        match username {
            Some(username) => {
                self.username = Some(username);
                self.connection.reply("235 2.7.0 Authentication successful");
            }
            None => self
                .connection
                .reply("501 5.5.2 Cannot decode the response"),
        }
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
