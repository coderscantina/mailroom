//! `mailroom-workload`: the capacity workloads behind the targets in the technical briefing.
//!
//! - `send` pushes generated mail over SMTP from concurrent clients and reports the rate,
//!   the acknowledgement latency and the server's memory.
//! - `load` writes a large mailbox straight into a data dir.
//! - `query` times inbox lists and searches against a data dir.
//! - `start` times `mailroom serve` from spawn to accepting SMTP and HTTP.

use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use anyhow::Context as _;
use clap::{Args, Parser, Subcommand};
use jiff::tz::TimeZone;
use lettre::transport::smtp::authentication::{Credentials, Mechanism};
use lettre::transport::smtp::client::AsyncSmtpConnection;
use lettre::transport::smtp::extension::ClientId;
use mailroom_api::{InboxName, Timestamp};
use mailroom_store::{Envelope, IngestedMessage, Retention, Search, Store, StoreOptions, Tuning};
use mailroom_workload::Generator;
use tokio::task::JoinSet;

#[derive(Debug, Parser)]
#[command(name = "mailroom-workload", about = "Capacity workloads for Mailroom")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Sends generated mail over SMTP from concurrent clients.
    Send(SendArgs),
    /// Writes generated mail straight into a data dir, with retention off.
    Load(LoadArgs),
    /// Times inbox lists and searches against a data dir.
    Query(QueryArgs),
    /// Times `mailroom serve` from spawn to accepting SMTP and HTTP.
    Start(StartArgs),
}

#[derive(Debug, Args)]
struct SendArgs {
    /// The server's SMTP address.
    #[arg(long, default_value = "127.0.0.1:1025")]
    smtp: SocketAddr,
    /// Concurrent clients, each on one connection it keeps open.
    #[arg(long, default_value_t = 20)]
    senders: usize,
    /// Messages to send in all.
    #[arg(long, default_value_t = 20_000)]
    count: u64,
    /// Message size in bytes, or with a unit: `50k`.
    #[arg(long, default_value = "50k", value_parser = parse_size)]
    size: usize,
    /// Inboxes the senders spread over, through their AUTH usernames.
    #[arg(long, default_value_t = 4)]
    inboxes: usize,
    #[arg(long, default_value_t = 1)]
    seed: u64,
    /// The server's process id. Its resident memory is sampled while sending.
    #[arg(long)]
    watch_pid: Option<u32>,
}

#[derive(Debug, Args)]
struct LoadArgs {
    #[arg(long)]
    data_dir: PathBuf,
    #[arg(long, default_value_t = 100_000)]
    count: u64,
    #[arg(long, default_value = "50k", value_parser = parse_size)]
    size: usize,
    /// Inboxes, each half the size of the one before.
    #[arg(long, default_value_t = 4)]
    inboxes: usize,
    /// Commits in flight at once.
    #[arg(long, default_value_t = 20)]
    concurrency: usize,
    /// The arrival times spread over this many days up to now.
    #[arg(long, default_value_t = 30)]
    days: i64,
    #[arg(long, default_value_t = 1)]
    seed: u64,
    #[command(flatten)]
    tuning: TuningArgs,
}

#[derive(Debug, Args)]
struct QueryArgs {
    #[arg(long)]
    data_dir: PathBuf,
    /// Times each query runs.
    #[arg(long, default_value_t = 200)]
    runs: usize,
    #[command(flatten)]
    tuning: TuningArgs,
}

#[derive(Debug, Args)]
struct StartArgs {
    /// The `mailroom` binary.
    #[arg(long)]
    bin: PathBuf,
    #[arg(long, default_value_t = 20)]
    runs: usize,
    /// Start on this data dir every time. Without it each run gets a new, empty one.
    #[arg(long)]
    data_dir: Option<PathBuf>,
}

/// The store settings milestone 02 tunes. Each defaults to the store's default.
#[derive(Debug, Args)]
struct TuningArgs {
    #[arg(long)]
    zstd_level: Option<i32>,
    #[arg(long)]
    writer_cache_kib: Option<u32>,
    #[arg(long)]
    reader_cache_kib: Option<u32>,
    #[arg(long)]
    mmap_mib: Option<u64>,
    #[arg(long)]
    max_batch: Option<usize>,
    #[arg(long)]
    wal_pages: Option<u32>,
    #[arg(long)]
    full_sync: bool,
}

impl TuningArgs {
    fn options(&self) -> StoreOptions {
        let defaults = Tuning::default();
        StoreOptions {
            tuning: Tuning {
                zstd_level: self.zstd_level.unwrap_or(defaults.zstd_level),
                writer_cache_kib: self.writer_cache_kib.unwrap_or(defaults.writer_cache_kib),
                reader_cache_kib: self.reader_cache_kib.unwrap_or(defaults.reader_cache_kib),
                mmap_bytes: self.mmap_mib.map_or(defaults.mmap_bytes, |mib| mib << 20),
                max_batch: self.max_batch.unwrap_or(defaults.max_batch),
                wal_autocheckpoint_pages: self
                    .wal_pages
                    .unwrap_or(defaults.wal_autocheckpoint_pages),
                full_sync: self.full_sync,
                ..defaults
            },
            ..StoreOptions::default()
        }
    }
}

fn parse_size(raw: &str) -> Result<usize, String> {
    let lower = raw.trim().to_ascii_lowercase();
    let (digits, factor) = match lower.strip_suffix('k') {
        Some(digits) => (digits, 1024),
        None => match lower.strip_suffix('m') {
            Some(digits) => (digits, 1024 * 1024),
            None => (lower.as_str(), 1),
        },
    };
    digits
        .parse::<usize>()
        .map(|number| number * factor)
        .map_err(|_| format!("{raw:?} is not a size like 50k"))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    match Cli::parse().command {
        Command::Send(args) => send(args).await,
        Command::Load(args) => load(args).await,
        Command::Query(args) => query(args).await,
        Command::Start(args) => start(args),
    }
}

/// Latencies in milliseconds with their percentiles.
#[derive(Debug, Default)]
struct Latencies(Vec<f64>);

impl Latencies {
    fn record(&mut self, elapsed: Duration) {
        self.0.push(elapsed.as_secs_f64() * 1000.0);
    }

    fn percentile(&mut self, percent: f64) -> f64 {
        if self.0.is_empty() {
            return 0.0;
        }
        self.0.sort_by(f64::total_cmp);
        let rank = (percent / 100.0 * self.0.len() as f64).ceil() as usize;
        self.0[rank.clamp(1, self.0.len()) - 1]
    }

    fn summary(&mut self) -> String {
        format!(
            "p50 {:.2} ms, p95 {:.2} ms, p99 {:.2} ms, max {:.2} ms",
            self.percentile(50.0),
            self.percentile(95.0),
            self.percentile(99.0),
            self.percentile(100.0)
        )
    }
}

/// The resident memory of a process in KiB, as `ps` reports it.
fn rss_kib(pid: u32) -> Option<u64> {
    let output = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    String::from_utf8(output.stdout).ok()?.trim().parse().ok()
}

fn mib(kib: u64) -> f64 {
    kib as f64 / 1024.0
}

async fn send(args: SendArgs) -> anyhow::Result<()> {
    let remaining = Arc::new(AtomicU64::new(args.count));
    let started = Instant::now();
    let mut senders = JoinSet::new();
    for sender in 0..args.senders {
        let remaining = Arc::clone(&remaining);
        let inbox = format!("load-{}", sender % args.inboxes.max(1));
        let mut generator = Generator::new(args.seed + sender as u64);
        senders.spawn(async move {
            let mut connection = connect(args.smtp, &inbox).await?;
            let mut acknowledged: Vec<(Duration, Duration)> = Vec::new();
            let mut bytes = 0u64;
            let mut failed = 0u64;
            // Takes one message off the shared count, until none is left.
            while remaining
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
                    left.checked_sub(1)
                })
                .is_ok()
            {
                let message = generator.message(&inbox, args.size);
                let envelope = lettre::address::Envelope::new(
                    Some(message.mail_from.parse()?),
                    vec![message.rcpt_to.parse()?],
                )?;
                let sent_at = Instant::now();
                match connection.send(&envelope, &message.raw).await {
                    Ok(_) => {
                        acknowledged.push((sent_at.duration_since(started), sent_at.elapsed()));
                        bytes += message.raw.len() as u64;
                    }
                    Err(error) => {
                        failed += 1;
                        eprintln!("sender {sender}: {error}");
                        connection = connect(args.smtp, &inbox).await?;
                    }
                }
            }
            connection.quit().await.ok();
            anyhow::Ok((acknowledged, bytes, failed))
        });
    }

    // Samples the server's memory until the senders are done.
    let done = Arc::new(tokio::sync::Notify::new());
    let sampler = args.watch_pid.map(|pid| {
        let done = Arc::clone(&done);
        tokio::spawn(async move {
            let mut samples = Vec::new();
            loop {
                tokio::select! {
                    () = done.notified() => return samples,
                    () = tokio::time::sleep(Duration::from_millis(200)) => {
                        samples.extend(rss_kib(pid));
                    }
                }
            }
        })
    });

    let mut latencies = Latencies::default();
    let mut per_second: Vec<u64> = Vec::new();
    let (mut bytes, mut failed) = (0u64, 0u64);
    while let Some(sender) = senders.join_next().await {
        let (acknowledged, sender_bytes, sender_failed) = sender??;
        bytes += sender_bytes;
        failed += sender_failed;
        for (sent_at, latency) in acknowledged {
            latencies.record(latency);
            let second = (sent_at + latency).as_secs() as usize;
            if per_second.len() <= second {
                per_second.resize(second + 1, 0);
            }
            per_second[second] += 1;
        }
    }
    let elapsed = started.elapsed().as_secs_f64();
    done.notify_one();

    let sent = latencies.0.len();
    println!(
        "sent {sent} messages of {} bytes from {} senders to {} inboxes in {elapsed:.2} s, {failed} failed",
        args.size, args.senders, args.inboxes
    );
    println!(
        "rate {:.0} msgs/s, {:.1} MiB/s",
        sent as f64 / elapsed,
        bytes as f64 / elapsed / 1_048_576.0
    );
    // The last second is partial, so it is left out of the per-second view.
    if per_second.len() > 2 {
        per_second.pop();
        let whole = &mut per_second[..];
        whole.sort_unstable();
        println!(
            "per second: min {}, median {}, max {} msgs",
            whole[0],
            whole[whole.len() / 2],
            whole[whole.len() - 1]
        );
    }
    println!("acknowledgement latency: {}", latencies.summary());
    if let Some(sampler) = sampler {
        let samples = sampler.await?;
        if let (Some(peak), Some(last)) = (samples.iter().max(), samples.last()) {
            println!(
                "server RSS over {} samples: peak {:.1} MiB, last {:.1} MiB",
                samples.len(),
                mib(*peak),
                mib(*last)
            );
        }
    }
    Ok(())
}

/// Opens one SMTP connection with lettre and authenticates as `username`.
async fn connect(smtp: SocketAddr, username: &str) -> anyhow::Result<AsyncSmtpConnection> {
    let hello = ClientId::Domain("workload.example".to_owned());
    let mut connection = AsyncSmtpConnection::connect_tokio1(
        smtp,
        Some(Duration::from_secs(30)),
        &hello,
        None,
        None,
    )
    .await
    .with_context(|| format!("cannot connect to {smtp}"))?;
    let credentials = Credentials::new(username.to_owned(), "workload".to_owned());
    connection.auth(&[Mechanism::Plain], &credentials).await?;
    Ok(connection)
}

/// The inbox of message `n`: each inbox gets half as many messages as the one before.
fn weighted_inbox(n: u64, inboxes: usize) -> usize {
    let slots = (1u64 << inboxes) - 1;
    let slot = n.wrapping_mul(0x9e37_79b9_7f4a_7c15) % slots;
    // Slots 0 to 2^(k-1)-1 are inbox 0, the next 2^(k-2) inbox 1, and so on.
    (inboxes as u32 - 1 - (slots - slot).ilog2()) as usize
}

async fn load(args: LoadArgs) -> anyhow::Result<()> {
    let store = Store::open(&args.data_dir, args.tuning.options()).await?;
    let now: Timestamp = jiff::Timestamp::now().into();
    let inboxes: Vec<InboxName> = (0..args.inboxes)
        .map(|n| InboxName::normalize(&format!("load-{n}")).expect("a valid name"))
        .collect();
    let unlimited = Retention {
        max_messages: None,
        max_age_hours: None,
    };
    for inbox in &inboxes {
        store.set_retention(inbox, unlimited, now).await?;
    }

    let span_ms = args.days * 86_400_000;
    let next = Arc::new(AtomicU64::new(0));
    let started = Instant::now();
    let mut workers = JoinSet::new();
    for worker in 0..args.concurrency {
        let (store, next, inboxes) = (store.clone(), Arc::clone(&next), inboxes.clone());
        let mut generator = Generator::new(args.seed + worker as u64);
        workers.spawn(async move {
            let mut latencies = Latencies::default();
            loop {
                let n = next.fetch_add(1, Ordering::Relaxed);
                if n >= args.count {
                    return anyhow::Ok(latencies);
                }
                let inbox = &inboxes[weighted_inbox(n, inboxes.len())];
                let message = generator.message(inbox.as_str(), args.size);
                // Arrival times rise with n from `days` ago to now.
                let age_ms = span_ms - (span_ms as i128 * n as i128 / args.count as i128) as i64;
                let incoming = IngestedMessage {
                    inbox: inbox.clone(),
                    received_at: Timestamp::from_millis(now.as_millis() - age_ms),
                    envelope: Envelope {
                        mail_from: message.mail_from,
                        rcpt_to: vec![message.rcpt_to],
                    },
                    smtp_username: Some(inbox.to_string()),
                    client_addr: None,
                    helo: None,
                    raw: message.raw,
                };
                let committing = Instant::now();
                store.commit(incoming).await?;
                latencies.record(committing.elapsed());
            }
        });
    }
    let mut latencies = Latencies::default();
    while let Some(worker) = workers.join_next().await {
        latencies.0.extend(worker??.0);
    }
    let elapsed = started.elapsed().as_secs_f64();
    let stats = store.stats().await?;
    store.close().await;
    let database = std::fs::metadata(args.data_dir.join("mailroom.db"))?.len();
    println!(
        "loaded {} messages of {} bytes into {} inboxes in {elapsed:.1} s: {:.0} msgs/s",
        args.count,
        args.size,
        args.inboxes,
        args.count as f64 / elapsed
    );
    println!("commit latency: {}", latencies.summary());
    println!(
        "store now holds {} messages, database {:.1} MiB after checkpoint ({:.1} KiB per message)",
        stats.message_count,
        database as f64 / 1_048_576.0,
        database as f64 / 1024.0 / f64::from(stats.message_count.max(1))
    );
    Ok(())
}

async fn query(args: QueryArgs) -> anyhow::Result<()> {
    let store = Store::open(&args.data_dir, args.tuning.options()).await?;
    let inboxes = store.inboxes().await?;
    let largest = inboxes
        .iter()
        .max_by_key(|inbox| inbox.total)
        .context("the data dir has no inbox")?;
    let total: u32 = inboxes.iter().map(|inbox| inbox.total).sum();
    println!(
        "{total} messages in {} inboxes, the largest is {} with {}",
        inboxes.len(),
        largest.name,
        largest.total
    );
    let name = largest.name.as_str();
    // (label, inbox, query). `ka` is the most common word of the vocabulary and in almost
    // every message. A number is in the subject of one message per generator.
    let queries: Vec<(&str, Option<&InboxName>, String)> = vec![
        ("inbox list, first page", Some(&largest.name), String::new()),
        ("all mail, first page", None, String::new()),
        ("common word", None, "ka".to_owned()),
        ("common word in inbox", Some(&largest.name), "ka".to_owned()),
        ("rare word", None, "4242".to_owned()),
        ("two words", None, "password tolen".to_owned()),
        ("phrase", None, "\"reset your password\"".to_owned()),
        ("prefix", None, "shami*".to_owned()),
        (
            "subject field in inbox",
            Some(&largest.name),
            "subject:weekly".to_owned(),
        ),
        ("from field", None, format!("from:{name}")),
        ("to field", None, "to:user42".to_owned()),
        ("word or word", None, "invoice OR welcome".to_owned()),
        (
            "word without word",
            Some(&largest.name),
            "password -reset".to_owned(),
        ),
        (
            "unread with attachment",
            Some(&largest.name),
            "is:unread has:attachment".to_owned(),
        ),
        ("last 7 days", None, "after:7d".to_owned()),
        ("word in the last day", None, "ka after:1d".to_owned()),
        ("larger than", None, "larger:49k".to_owned()),
        ("tag", None, "tag:checkout".to_owned()),
        ("header", None, "header:X-Mailer=mailroom".to_owned()),
        (
            "message id",
            None,
            "message-id:nobody@nowhere.example".to_owned(),
        ),
    ];

    let mut all = Latencies::default();
    let mut worst: (f64, &str) = (0.0, "");
    println!(
        "{:<28} {:>9} {:>9} {:>9} {:>9}  total",
        "query", "p50 ms", "p95 ms", "max ms", "first ms"
    );
    for (label, inbox, q) in &queries {
        let mut latencies = Latencies::default();
        let mut matched = 0;
        let mut before = None;
        for run in 0..args.runs {
            let search = Search {
                q: q.clone(),
                tz: TimeZone::UTC,
                now: jiff::Timestamp::now().into(),
            };
            let started = Instant::now();
            let page = store.messages(*inbox, &search, before, 50).await?;
            latencies.record(started.elapsed());
            matched = page.total;
            // Every fourth run reads the first page again, the others page on.
            before = if run % 4 == 3 { None } else { page.next_cursor };
        }
        let first = latencies.0[0];
        let p95 = latencies.percentile(95.0);
        println!(
            "{label:<28} {:>9.2} {p95:>9.2} {:>9.2} {first:>9.2}  {matched}",
            latencies.percentile(50.0),
            latencies.percentile(100.0),
        );
        if p95 > worst.0 {
            worst = (p95, label);
        }
        all.0.extend(latencies.0);
    }
    println!(
        "all {} runs: {}; worst query p95 {:.2} ms ({})",
        all.0.len(),
        all.summary(),
        worst.0,
        worst.1
    );
    store.close().await;
    Ok(())
}

fn start(args: StartArgs) -> anyhow::Result<()> {
    let mut startups = Latencies::default();
    let mut idle_rss = Vec::new();
    for _ in 0..args.runs {
        let fresh = tempfile::tempdir()?;
        let data_dir = args
            .data_dir
            .clone()
            .unwrap_or_else(|| fresh.path().to_owned());
        let (smtp, http) = (free_port()?, free_port()?);
        let started = Instant::now();
        let mut server = std::process::Command::new(&args.bin)
            .arg("serve")
            .arg("--data-dir")
            .arg(&data_dir)
            .args([
                "--smtp-bind",
                &smtp.to_string(),
                "--http-bind",
                &http.to_string(),
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| format!("cannot start {}", args.bin.display()))?;
        // Ready means both listeners take a connection.
        while TcpStream::connect(smtp).is_err() || TcpStream::connect(http).is_err() {
            anyhow::ensure!(
                server.try_wait()?.is_none(),
                "the server exited while starting"
            );
            anyhow::ensure!(
                started.elapsed() < Duration::from_secs(10),
                "the server did not start"
            );
            std::thread::sleep(Duration::from_micros(200));
        }
        startups.record(started.elapsed());
        // Idle memory, once the startup work has settled.
        std::thread::sleep(Duration::from_secs(1));
        idle_rss.extend(rss_kib(server.id()));
        // Ctrl-c, so the server shuts down as it would for a person.
        std::process::Command::new("kill")
            .args(["-INT", &server.id().to_string()])
            .status()?;
        server.wait()?;
    }
    idle_rss.sort_unstable();
    println!(
        "{} starts of {} on {}: {}",
        args.runs,
        args.bin.display(),
        if args.data_dir.is_some() {
            "the given data dir"
        } else {
            "an empty data dir"
        },
        startups.summary()
    );
    if let (Some(low), Some(high)) = (idle_rss.first(), idle_rss.last()) {
        println!(
            "idle RSS one second after start: median {:.1} MiB, min {:.1} MiB, max {:.1} MiB",
            mib(idle_rss[idle_rss.len() / 2]),
            mib(*low),
            mib(*high)
        );
    }
    Ok(())
}

/// A loopback address with a port that was free a moment ago.
fn free_port() -> anyhow::Result<SocketAddr> {
    Ok(TcpListener::bind("127.0.0.1:0")?.local_addr()?)
}
