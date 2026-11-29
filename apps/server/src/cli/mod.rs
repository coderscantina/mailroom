//! The client commands: `mcp`, `sendmail`, `wait`, `list`, `ingest` and `export`. They talk
//! to a running server over HTTP, except `ingest` and `export` with `--data-dir`, which
//! open the data dir themselves.

mod bridge;
pub mod client;
mod mbox;
mod sendmail;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::Context as _;
use clap::{ArgGroup, Args, ValueEnum};
use mailroom_api::extract::WaitResult;
use mailroom_api::{Id, InboxName, MessageSummary, Page, Timestamp};
use mailroom_store::{IngestedMessage, Search, Store, StoreOptions};

use crate::config::Command;
use client::{Client, encode, query};

pub const DEFAULT_URL: &str = "http://127.0.0.1:8025";

/// `wait` ran out of time, as `timeout(1)` exits.
pub const EXIT_TIMEOUT: u8 = 124;

/// Where the running server is.
#[derive(Debug, Clone, Args)]
pub struct Remote {
    /// The running server.
    #[arg(long, env = "MAILROOM_URL", default_value = DEFAULT_URL)]
    pub url: String,

    /// File with the access token, when the server needs one. `MAILROOM_TOKEN` also works.
    #[arg(long, env = "MAILROOM_TOKEN_FILE")]
    pub token_file: Option<PathBuf>,
}

#[derive(Debug, Clone, Args)]
pub struct McpArgs {
    #[command(flatten)]
    pub remote: Remote,
}

#[derive(Debug, Clone, Args)]
pub struct SendmailArgs {
    /// sendmail flags and recipients. See `mailroom sendmail --help`.
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    pub args: Vec<String>,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum ExtractArg {
    Code,
    Link,
}

#[derive(Debug, Clone, Args)]
#[command(after_help = "Exits 0 with the mail, 124 when the timeout runs out, 1 on other errors.")]
pub struct WaitArgs {
    /// The inbox to watch. An unknown name waits for its first mail.
    #[arg(long)]
    pub inbox: String,

    /// Only mail matching this search, such as `to:bob subject:reset`.
    #[arg(long, short)]
    pub query: Option<String>,

    /// Which mail counts: `now`, a duration like `2m` for mail that may already be there,
    /// `0` for all, a message id or an RFC 3339 time.
    #[arg(long, default_value = "now")]
    pub since: String,

    /// How many matching messages to wait for, 1 to 100.
    #[arg(long, default_value_t = 1)]
    pub count: u32,

    /// How long to wait: `500ms`, `10s`, `2m`, at most 120s.
    #[arg(long, default_value = "10s")]
    pub timeout: String,

    /// Wait for mail with a one-time code or a main link, and print only that.
    #[arg(long, value_enum)]
    pub extract: Option<ExtractArg>,

    /// Print the API's JSON instead.
    #[arg(long)]
    pub json: bool,

    #[command(flatten)]
    pub remote: Remote,
}

#[derive(Debug, Clone, Args)]
pub struct ListArgs {
    /// Only this inbox.
    #[arg(long)]
    pub inbox: Option<String>,

    /// Only mail matching this search.
    #[arg(long, short)]
    pub query: Option<String>,

    /// How many messages, 1 to 500.
    #[arg(long, default_value_t = 20)]
    pub limit: u32,

    /// Print the API's JSON instead.
    #[arg(long)]
    pub json: bool,

    #[command(flatten)]
    pub remote: Remote,
}

#[derive(Debug, Clone, Args)]
pub struct IngestArgs {
    /// .eml files, folders of .eml files and mbox files, stored in this order.
    #[arg(required = true)]
    pub paths: Vec<PathBuf>,

    /// The inbox, unless a message has an X-Inbox header.
    #[arg(long)]
    pub inbox: Option<String>,

    /// Store into this data dir directly, without a server. Stop a server that uses it first.
    #[arg(long)]
    pub data_dir: Option<PathBuf>,

    #[command(flatten)]
    pub remote: Remote,
}

#[derive(Debug, Clone, Args)]
#[command(group(ArgGroup::new("target").required(true).args(["mbox", "dir"])))]
pub struct ExportArgs {
    /// The inbox to export, oldest message first.
    #[arg(long)]
    pub inbox: String,

    /// Write one mbox file.
    #[arg(long)]
    pub mbox: Option<PathBuf>,

    /// Write one `<id>.eml` file per message into this folder.
    #[arg(long)]
    pub dir: Option<PathBuf>,

    /// Read this data dir directly, without a server.
    #[arg(long)]
    pub data_dir: Option<PathBuf>,

    #[command(flatten)]
    pub remote: Remote,
}

/// Runs a client command and prints its error.
pub async fn run(command: Command) -> ExitCode {
    let result = match command {
        Command::Serve(_) => unreachable!("serve runs the server"),
        Command::Sendmail(args) => return sendmail::run(args.args).await,
        Command::Mcp(args) => match Client::new(&args.remote) {
            Ok(client) => bridge::run(client).await,
            Err(error) => Err(error),
        },
        Command::Wait(args) => return wait(args).await,
        Command::List(args) => list(args).await,
        Command::Ingest(args) => ingest(args).await,
        Command::Export(args) => export(args).await,
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("mailroom: {error:#}");
            ExitCode::FAILURE
        }
    }
}

/// Sendmail mode, for a binary called `sendmail`.
pub async fn sendmail(args: Vec<String>) -> ExitCode {
    sendmail::run(args).await
}

async fn wait(args: WaitArgs) -> ExitCode {
    let fail = |error: anyhow::Error| {
        eprintln!("mailroom wait: {error:#}");
        ExitCode::FAILURE
    };
    let client = match Client::new(&args.remote) {
        Ok(client) => client,
        Err(error) => return fail(error),
    };
    let count = args.count.to_string();
    let mut pairs = vec![
        ("inbox", args.inbox.as_str()),
        ("since", args.since.as_str()),
        ("count", count.as_str()),
        ("timeout", args.timeout.as_str()),
    ];
    if let Some(q) = &args.query {
        pairs.push(("q", q));
    }
    match args.extract {
        Some(ExtractArg::Code) => pairs.push(("extract", "code")),
        Some(ExtractArg::Link) => pairs.push(("extract", "link")),
        None => {}
    }
    let path = format!("/api/wait{}", query(pairs));
    let reply = match client
        .send(hyper::Method::GET, &path, &[], Vec::new())
        .await
    {
        Ok(reply) => reply,
        Err(error) => return fail(error),
    };
    if reply.status == hyper::StatusCode::REQUEST_TIMEOUT {
        eprintln!("mailroom wait: {}", reply.error_message());
        return ExitCode::from(EXIT_TIMEOUT);
    }
    if args.json && reply.status.is_success() {
        println!("{}", String::from_utf8_lossy(&reply.body).trim_end());
        return ExitCode::SUCCESS;
    }
    let result: WaitResult = match reply.json() {
        Ok(result) => result,
        Err(error) => return fail(error),
    };
    match args.extract {
        Some(ExtractArg::Code) => println!("{}", result.code.unwrap_or_default()),
        Some(ExtractArg::Link) => println!("{}", result.link.unwrap_or_default()),
        None => print_messages(&result.messages),
    }
    ExitCode::SUCCESS
}

async fn list(args: ListArgs) -> anyhow::Result<()> {
    let client = Client::new(&args.remote)?;
    let limit = args.limit.to_string();
    let mut pairs = vec![("limit", limit.as_str())];
    if let Some(q) = &args.query {
        pairs.push(("q", q));
    }
    let path = match &args.inbox {
        Some(inbox) => format!("/api/inboxes/{}/messages{}", encode(inbox), query(pairs)),
        None => format!("/api/messages{}", query(pairs)),
    };
    let reply = client
        .send(hyper::Method::GET, &path, &[], Vec::new())
        .await?;
    if args.json && reply.status.is_success() {
        println!("{}", String::from_utf8_lossy(&reply.body).trim_end());
        return Ok(());
    }
    let page: Page<MessageSummary> = reply.json()?;
    print_messages(&page.items);
    let shown = page.items.len() as u32;
    if page.total > shown {
        eprintln!("{shown} of {} shown. Pass --limit for more.", page.total);
    } else if shown == 0 {
        eprintln!("No messages.");
    }
    Ok(())
}

/// One line per message: id, time, inbox, sender and subject.
fn print_messages(messages: &[MessageSummary]) {
    let width = messages
        .iter()
        .map(|message| message.inbox.as_str().len())
        .max()
        .unwrap_or(0);
    for message in messages {
        let at = message.received_at.as_jiff().strftime("%Y-%m-%d %H:%M:%S");
        let from = message
            .from
            .as_ref()
            .map_or("", |from| from.address.as_str());
        println!(
            "{}  {at}  {:width$}  {from}  {}",
            message.id,
            message.inbox.as_str(),
            message.subject
        );
    }
}

async fn ingest(args: IngestArgs) -> anyhow::Result<()> {
    let inbox = args
        .inbox
        .as_deref()
        .map(|name| {
            InboxName::normalize(name).with_context(|| format!("{name:?} is not an inbox name"))
        })
        .transpose()?;
    let mut messages = Vec::new();
    for path in &args.paths {
        read_messages(path, &mut messages)?;
    }
    let source = Source::open(&args.remote, args.data_dir.as_deref()).await?;
    let total = messages.len();
    let result = async {
        for (n, raw) in messages.into_iter().enumerate() {
            source
                .ingest(raw, inbox.as_ref())
                .await
                .with_context(|| format!("message {} of {total}", n + 1))?;
        }
        anyhow::Ok(())
    }
    .await;
    source.close().await;
    result?;
    let inbox = inbox.map_or_else(|| "default".to_owned(), |inbox| inbox.to_string());
    eprintln!("Stored {total} messages in {inbox}, or the inbox their X-Inbox header names.");
    Ok(())
}

/// Reads a .eml file, an mbox or a folder of .eml files, sorted by name.
fn read_messages(path: &Path, messages: &mut Vec<Vec<u8>>) -> anyhow::Result<()> {
    if path.is_dir() {
        let mut files: Vec<PathBuf> = std::fs::read_dir(path)
            .with_context(|| format!("cannot read {}", path.display()))?
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|file| {
                file.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("eml"))
            })
            .collect();
        files.sort();
        for file in files {
            messages.push(read(&file)?);
        }
        return Ok(());
    }
    let bytes = read(path)?;
    match mbox::is_mbox(&bytes) {
        true => messages.extend(mbox::read(&bytes)),
        false => messages.push(bytes),
    }
    Ok(())
}

fn read(path: &Path) -> anyhow::Result<Vec<u8>> {
    std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))
}

async fn export(args: ExportArgs) -> anyhow::Result<()> {
    let inbox = InboxName::normalize(&args.inbox)
        .with_context(|| format!("{:?} is not an inbox name", args.inbox))?;
    let source = Source::open(&args.remote, args.data_dir.as_deref()).await?;
    let result = write_export(&source, &inbox, &args).await;
    source.close().await;
    let count = result?;
    let target = args
        .mbox
        .as_ref()
        .or(args.dir.as_ref())
        .map(|p| p.display());
    eprintln!(
        "Wrote {count} messages from {inbox} to {}.",
        target.expect("clap requires one")
    );
    Ok(())
}

async fn write_export(
    source: &Source,
    inbox: &InboxName,
    args: &ExportArgs,
) -> anyhow::Result<usize> {
    let messages = source.messages(inbox).await?;
    if let Some(dir) = &args.dir {
        std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
        for message in &messages {
            let raw = source.raw(message.id).await?;
            let file = dir.join(format!("{}.eml", message.id));
            std::fs::write(&file, raw)
                .with_context(|| format!("cannot write {}", file.display()))?;
        }
    }
    if let Some(file) = &args.mbox {
        let mut out = Vec::new();
        for message in &messages {
            let raw = source.raw(message.id).await?;
            let sender = message
                .from
                .as_ref()
                .map_or("", |from| from.address.as_str());
            mbox::write(&mut out, sender, message.received_at, &raw);
        }
        std::fs::write(file, out).with_context(|| format!("cannot write {}", file.display()))?;
    }
    Ok(messages.len())
}

/// Where `ingest` and `export` read and write: the running server, or a data dir.
enum Source {
    Server(Client),
    Offline(Store),
}

impl Source {
    async fn open(remote: &Remote, data_dir: Option<&Path>) -> anyhow::Result<Self> {
        Ok(match data_dir {
            Some(dir) => Self::Offline(
                Store::open(dir, StoreOptions::default())
                    .await
                    .with_context(|| format!("cannot open the data dir {}", dir.display()))?,
            ),
            None => Self::Server(Client::new(remote)?),
        })
    }

    async fn ingest(&self, raw: Vec<u8>, inbox: Option<&InboxName>) -> anyhow::Result<()> {
        match self {
            Self::Server(client) => {
                let pairs = inbox.map(|inbox| ("inbox", inbox.as_str()));
                let path = format!("/api/messages{}", query(pairs));
                let _: MessageSummary = client.post_message(&path, raw).await?;
            }
            Self::Offline(store) => {
                let message = IngestedMessage {
                    inbox: inbox.cloned().unwrap_or_else(InboxName::default_inbox),
                    received_at: Timestamp::from(jiff::Timestamp::now()),
                    envelope: crate::ingest::envelope(&raw, None, Vec::new()),
                    smtp_username: None,
                    client_addr: None,
                    helo: None,
                    raw,
                };
                store.commit(message).await?;
            }
        }
        Ok(())
    }

    /// Every message of `inbox`, oldest first.
    async fn messages(&self, inbox: &InboxName) -> anyhow::Result<Vec<MessageSummary>> {
        const PAGE: u32 = 500;
        let mut all = Vec::new();
        let mut before: Option<Id> = None;
        loop {
            let page = match self {
                Self::Server(client) => {
                    let limit = PAGE.to_string();
                    let cursor = before.map(|id| id.to_string());
                    let mut pairs = vec![("limit", limit.as_str())];
                    if let Some(cursor) = &cursor {
                        pairs.push(("before", cursor));
                    }
                    let path = format!("/api/inboxes/{}/messages{}", inbox, query(pairs));
                    client.get::<Page<MessageSummary>>(&path).await?
                }
                Self::Offline(store) => {
                    let search = Search {
                        q: String::new(),
                        tz: jiff::tz::TimeZone::UTC,
                        now: Timestamp::from(jiff::Timestamp::now()),
                    };
                    store.messages(Some(inbox), &search, before, PAGE).await?
                }
            };
            all.extend(page.items);
            match page.next_cursor {
                Some(next) => before = Some(next),
                None => break,
            }
        }
        all.reverse();
        Ok(all)
    }

    async fn raw(&self, id: Id) -> anyhow::Result<Vec<u8>> {
        match self {
            Self::Server(client) => {
                let reply = client
                    .send(
                        hyper::Method::GET,
                        &format!("/api/messages/{id}/raw"),
                        &[],
                        Vec::new(),
                    )
                    .await?;
                if !reply.status.is_success() {
                    anyhow::bail!("{}", reply.error_message());
                }
                Ok(reply.body.to_vec())
            }
            Self::Offline(store) => store
                .raw(id)
                .await?
                .with_context(|| format!("message {id} is gone")),
        }
    }

    /// Checkpoints an opened data dir.
    async fn close(self) {
        if let Self::Offline(store) = self {
            store.close().await;
        }
    }
}
