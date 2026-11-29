//! SQLite storage: schema and migrations, the single writer, FTS search, retention and the
//! disk reserve guard (decision 0003). The signatures here are what the server and the HTTP
//! layer call. The store has no clock: callers pass every time it needs.
//!
//! One database, `mailroom.db`, in WAL mode. One writer task owns the writing connection
//! and commits waiting messages together. Reads go through a small pool of read-only
//! connections. The raw message is stored once, zstd-compressed, and everything a list or a
//! search needs sits next to it in the summary row and the FTS5 index.

mod detail;
mod extract;
mod html;
mod query;
mod writer;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use jiff::tz::TimeZone;
use mailroom_api::{Id, InboxName, InboxSummary, MessageSummary, Page, Timestamp};
use sqlx::ConnectOptions as _;
use sqlx::sqlite::{
    SqliteAutoVacuum, SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions,
    SqliteSynchronous,
};
use tokio::sync::{Semaphore, mpsc, oneshot};

pub use crate::detail::PartContent;
pub use crate::extract::{Match, Order, Since, Window};
use crate::writer::{ChaosMap, CommitJob, Job, Prepared, Writer, reindex_search};
pub use crate::writer::{InboxChange, Select};

/// The database file in the data dir.
const DATABASE_FILE: &str = "mailroom.db";

/// Jobs the writer queue holds. Its real bound is [`Tuning::queue_bytes`].
const QUEUE_JOBS: usize = 1024;

/// A message up to this size is parsed and compressed on the calling task, which takes well
/// under a millisecond. A larger one goes to the blocking pool.
const INLINE_PREPARE_BYTES: usize = 256 * 1024;

/// Limits the store enforces.
#[derive(Debug, Clone)]
pub struct StoreOptions {
    /// Free disk the data dir keeps. Below it, `commit` returns [`StoreError::InsufficientStorage`].
    pub disk_reserve_bytes: u64,
    pub tuning: Tuning,
}

impl Default for StoreOptions {
    fn default() -> Self {
        Self {
            disk_reserve_bytes: 1024 * 1024 * 1024,
            tuning: Tuning::default(),
        }
    }
}

/// Storage settings without a flag. The defaults are the values milestone 02 measured
/// against the targets (docs/evidence/m02-workspace-storage-and-ingest.md);
/// `mailroom-workload` varies them.
#[derive(Debug, Clone)]
pub struct Tuning {
    /// zstd level for raw messages.
    pub zstd_level: i32,
    /// SQLite page cache of the writer connection, in KiB.
    pub writer_cache_kib: u32,
    /// SQLite page cache of each read connection, in KiB.
    pub reader_cache_kib: u32,
    /// Memory-mapped I/O per connection, in bytes. 0 turns it off.
    pub mmap_bytes: u64,
    /// Read connections.
    pub readers: u32,
    /// Most messages one transaction commits.
    pub max_batch: usize,
    /// Most messages retention deletes from one inbox in one transaction.
    pub purge_batch: u32,
    /// Raw bytes of messages that may wait for their commit. Past it, `commit` is
    /// [`StoreError::Busy`]. One message larger than this still passes on its own.
    pub queue_bytes: usize,
    /// Pages in the write-ahead log before SQLite checkpoints it.
    pub wal_autocheckpoint_pages: u32,
    /// `synchronous = FULL`: sync the log on every commit, which also survives power loss.
    /// Off, a commit survives the process being killed, which is what the contract asks.
    pub full_sync: bool,
    /// FTS5 `automerge`: how many index segments of one size may pile up before commits
    /// start merging them, a little with each commit. 0 turns that off, and FTS5 then merges
    /// 16 segments in one go, which stalls ingest for up to seconds.
    pub fts_automerge: u32,
    /// FTS5 `deletemerge`: the share of deleted entries, in percent, from which a segment
    /// is merged to drop them.
    pub fts_deletemerge: u32,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            zstd_level: 3,
            writer_cache_kib: 4 * 1024,
            reader_cache_kib: 2 * 1024,
            mmap_bytes: 0,
            readers: 4,
            max_batch: 64,
            purge_batch: 500,
            queue_bytes: 64 * 1024 * 1024,
            wal_autocheckpoint_pages: 16000,
            full_sync: false,
            fts_automerge: 8,
            fts_deletemerge: 50,
        }
    }
}

/// The retention caps of an inbox. `None` turns a cap off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retention {
    pub max_messages: Option<u32>,
    pub max_age_hours: Option<u32>,
}

impl Default for Retention {
    /// 1,000 messages and 7 days, as a new inbox gets them.
    fn default() -> Self {
        Self {
            max_messages: Some(1000),
            max_age_hours: Some(7 * 24),
        }
    }
}

/// Messages retention deleted from one inbox, for the `message.deleted` event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Purged {
    pub inbox: InboxName,
    pub ids: Vec<Id>,
    /// The inbox's counts after the purge.
    pub total: u32,
    pub unread: u32,
}

/// Sizes for `GET /api/info`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stats {
    pub inbox_count: u32,
    pub message_count: u32,
    /// The database file plus its write-ahead log.
    pub db_bytes: u64,
}

/// A search over stored messages, as the API's `q` and `tz` parameters give it.
#[derive(Debug, Clone)]
pub struct Search {
    /// A query in the search language. Empty matches every message.
    pub q: String,
    /// The zone for dates and times in `q`.
    pub tz: TimeZone,
    /// The moment durations and `today` count from.
    pub now: Timestamp,
}

/// The SMTP envelope. Empty recipients for `ingest` and `POST /api/messages`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Envelope {
    pub mail_from: String,
    pub rcpt_to: Vec<String>,
}

/// One received message, ready to commit.
#[derive(Debug, Clone)]
pub struct IngestedMessage {
    /// The inbox the session picked: the SMTP username, `--inbox` or `default`. An `X-Inbox`
    /// header in the message wins over it.
    pub inbox: InboxName,
    pub received_at: Timestamp,
    pub envelope: Envelope,
    pub smtp_username: Option<String>,
    /// None without an SMTP session.
    pub client_addr: Option<SocketAddr>,
    pub helo: Option<String>,
    /// The message exactly as received.
    pub raw: Vec<u8>,
}

/// What a commit changed, for the live events the caller publishes after it.
#[derive(Debug, Clone)]
pub struct Committed {
    pub summary: MessageSummary,
    /// The message created its inbox.
    pub inbox_created: bool,
    /// The inbox's counts after the commit.
    pub total: u32,
    pub unread: u32,
    /// Messages the inbox's count cap removed in the same commit. When several messages for
    /// one inbox commit together, the last of them carries the list.
    pub deleted: Vec<Id>,
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// `q` does not parse. Offsets are in Unicode code points.
    #[error("{message}")]
    InvalidQuery {
        message: String,
        position: u32,
        length: u32,
        expected: String,
    },
    #[error("free disk is below the reserve")]
    InsufficientStorage,
    #[error("the ingest queue is full")]
    Busy,
    /// A tag change would leave a message with more than 32 tags.
    #[error("a message would have more than {} tags", mailroom_mail::MAX_TAGS)]
    TooManyTags,
    #[error("storage I/O failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("the database failed: {0}")]
    Database(String),
    /// The data dir has a migration this binary does not know.
    #[error(
        "the database in this data dir was written by a newer Mailroom (schema {version}). \
         Upgrade Mailroom, or start it with another --data-dir"
    )]
    NewerDatabase { version: i64 },
    #[error("the store is closed")]
    Closed,
}

impl StoreError {
    pub(crate) fn database(error: impl std::fmt::Display) -> Self {
        Self::Database(error.to_string())
    }
}

impl From<sqlx::Error> for StoreError {
    fn from(error: sqlx::Error) -> Self {
        Self::database(error)
    }
}

impl From<mailroom_mail::search::QueryError> for StoreError {
    fn from(error: mailroom_mail::search::QueryError) -> Self {
        Self::InvalidQuery {
            message: error.message,
            position: error.position,
            length: error.length,
            expected: error.expected,
        }
    }
}

pub type Result<T, E = StoreError> = std::result::Result<T, E>;

/// The message store of one data dir. Cheap to clone and shared by every task.
#[derive(Debug, Clone)]
pub struct Store {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    data_dir: PathBuf,
    options: StoreOptions,
    read: SqlitePool,
    jobs: mpsc::Sender<Job>,
    /// The byte budget of the ingest queue, in KiB.
    queue: Arc<Semaphore>,
    chaos: ChaosMap,
}

/// Creates `dir` and missing parents. On Unix a data dir made here is 0700, since it holds
/// captured mail; one that exists keeps its mode.
async fn create_data_dir(dir: &Path) -> std::io::Result<()> {
    let mut builder = tokio::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    if !dir.exists() {
        if let Some(parent) = dir.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        builder.recursive(false).mode(0o700);
    }
    match builder.create(dir).await {
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        done => done,
    }
}

impl Store {
    /// Opens the store in `data_dir`, creating the directory and the database when they are
    /// missing, and brings the schema up to date. Fails with [`StoreError::NewerDatabase`]
    /// on a database from a newer Mailroom.
    pub async fn open(data_dir: impl Into<PathBuf>, options: StoreOptions) -> Result<Self> {
        let data_dir = data_dir.into();
        create_data_dir(&data_dir).await?;
        let tuning = &options.tuning;
        let connect = SqliteConnectOptions::new()
            .filename(data_dir.join(DATABASE_FILE))
            .busy_timeout(Duration::from_secs(5))
            .pragma("mmap_size", tuning.mmap_bytes.to_string())
            .pragma("temp_store", "MEMORY");

        let mut writer = connect
            .clone()
            .create_if_missing(true)
            // Incremental vacuum has to be chosen before the first table exists.
            .auto_vacuum(SqliteAutoVacuum::Incremental)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(if tuning.full_sync {
                SqliteSynchronous::Full
            } else {
                SqliteSynchronous::Normal
            })
            .pragma("cache_size", format!("-{}", tuning.writer_cache_kib))
            .pragma(
                "wal_autocheckpoint",
                tuning.wal_autocheckpoint_pages.to_string(),
            )
            .connect()
            .await?;
        match sqlx::migrate!("./migrations").run(&mut writer).await {
            Ok(()) => {}
            Err(sqlx::migrate::MigrateError::VersionMissing(version)) => {
                return Err(StoreError::NewerDatabase { version });
            }
            Err(error) => return Err(StoreError::database(error)),
        }
        reindex_search(&mut writer).await?;

        // Read connections open on first use and close again when idle.
        let read = SqlitePoolOptions::new()
            .max_connections(tuning.readers)
            .min_connections(0)
            .idle_timeout(Duration::from_secs(60))
            .connect_lazy_with(
                connect
                    .read_only(true)
                    .pragma("cache_size", format!("-{}", tuning.reader_cache_kib)),
            );

        let (jobs, queue) = mpsc::channel(QUEUE_JOBS);
        let budget = Semaphore::new(tuning.queue_bytes.div_ceil(1024).max(1));
        let writer = Writer::new(writer, tuning.clone()).await?;
        let chaos = writer.chaos();
        tokio::spawn(writer.run(queue));
        Ok(Self {
            inner: Arc::new(Inner {
                data_dir,
                options,
                read,
                jobs,
                queue: Arc::new(budget),
                chaos,
            }),
        })
    }

    /// Stops the writer after the jobs it already has and closes every connection, which
    /// checkpoints the write-ahead log. Later calls fail with [`StoreError::Closed`].
    pub async fn close(&self) {
        // Readers go first: the writer has to be the last connection to checkpoint the log.
        self.inner.read.close().await;
        let (reply, closed) = oneshot::channel();
        if self.inner.jobs.send(Job::Close(reply)).await.is_ok() {
            let _ = closed.await;
        }
    }

    pub fn data_dir(&self) -> &Path {
        &self.inner.data_dir
    }

    /// All inboxes, sorted by name.
    pub async fn inboxes(&self) -> Result<Vec<InboxSummary>> {
        query::inboxes(&self.inner.read).await
    }

    /// Counts and the size of the database on disk.
    pub async fn stats(&self) -> Result<Stats> {
        let (inbox_count, message_count): (u32, u32) =
            sqlx::query_as("SELECT count(*), coalesce(sum(total), 0) FROM inboxes")
                .fetch_one(&self.inner.read)
                .await?;
        let database = self.inner.data_dir.join(DATABASE_FILE);
        let mut db_bytes = tokio::fs::metadata(&database).await?.len();
        let log = self.inner.data_dir.join(format!("{DATABASE_FILE}-wal"));
        if let Ok(log) = tokio::fs::metadata(log).await {
            db_bytes += log.len();
        }
        Ok(Stats {
            inbox_count,
            message_count,
            db_bytes,
        })
    }

    /// Messages matching `search`, newest first, limited to `inbox` when given. `before` is
    /// the cursor from the previous page. An unknown inbox gives an empty page.
    pub async fn messages(
        &self,
        inbox: Option<&InboxName>,
        search: &Search,
        before: Option<Id>,
        limit: u32,
    ) -> Result<Page<MessageSummary>> {
        let query = mailroom_mail::search::parse(&search.q)?;
        let (tz, now) = (&search.tz, search.now);
        query::page(&self.inner.read, &query, inbox, tz, now, before, limit).await
    }

    /// The stored bytes of a message, unchanged. `None` for an unknown id.
    pub async fn raw(&self, id: Id) -> Result<Option<Vec<u8>>> {
        query::raw(&self.inner.read, id).await
    }

    /// Parses, stores and commits one message. It returns only after the commit, so SMTP
    /// may answer 250 then. Creates the inbox on first use, and keeps the inbox within its
    /// count cap in the same transaction.
    ///
    /// Fails with [`StoreError::InsufficientStorage`] when free disk is below the reserve
    /// and with [`StoreError::Busy`] when the ingest queue is full. Both mean: try again.
    pub async fn commit(&self, message: IngestedMessage) -> Result<Committed> {
        let inner = &self.inner;
        if fs4::available_space(&inner.data_dir)? < inner.options.disk_reserve_bytes {
            return Err(StoreError::InsufficientStorage);
        }
        // A message larger than the whole budget takes all of it and passes alone.
        let budget = inner.options.tuning.queue_bytes.div_ceil(1024).max(1);
        let permits = message.raw.len().div_ceil(1024).clamp(1, budget);
        let permits = u32::try_from(permits).unwrap_or(u32::MAX);
        let permit = Arc::clone(&inner.queue)
            .try_acquire_many_owned(permits)
            .map_err(|_| StoreError::Busy)?;

        let level = inner.options.tuning.zstd_level;
        let message = if message.raw.len() <= INLINE_PREPARE_BYTES {
            Prepared::new(message, level)?
        } else {
            tokio::task::spawn_blocking(move || Prepared::new(message, level))
                .await
                .map_err(StoreError::database)??
        };
        let (reply, committed) = oneshot::channel();
        let job = Job::Commit(Box::new(CommitJob {
            message,
            reply,
            permit,
        }));
        inner.jobs.try_send(job).map_err(|error| match error {
            mpsc::error::TrySendError::Full(_) => StoreError::Busy,
            mpsc::error::TrySendError::Closed(_) => StoreError::Closed,
        })?;
        committed.await.map_err(|_| StoreError::Closed)?
    }

    /// Deletes the oldest messages of every inbox over its count or age cap, in batches so
    /// ingest is never blocked for long. `now` is the moment the age cap counts from. The
    /// server calls this every minute. Returns what was deleted, one entry per inbox.
    pub async fn retain(&self, now: Timestamp) -> Result<Vec<Purged>> {
        let mut purged: Vec<Purged> = Vec::new();
        loop {
            let (reply, step) = oneshot::channel();
            self.send(Job::Retain { now, reply }).await?;
            let step = step.await.map_err(|_| StoreError::Closed)??;
            for batch in step.purged {
                match purged.iter_mut().find(|known| known.inbox == batch.inbox) {
                    Some(known) => {
                        known.ids.extend(batch.ids);
                        known.total = batch.total;
                        known.unread = batch.unread;
                    }
                    None => purged.push(batch),
                }
            }
            if !step.more {
                return Ok(purged);
            }
        }
    }

    /// Sets the retention caps of an inbox, creating it when it does not exist. They apply
    /// from the next commit and the next [`Store::retain`].
    pub async fn set_retention(
        &self,
        inbox: &InboxName,
        retention: Retention,
        now: Timestamp,
    ) -> Result<()> {
        let (reply, done) = oneshot::channel();
        self.send(Job::SetRetention {
            inbox: inbox.clone(),
            retention,
            now,
            reply,
        })
        .await?;
        done.await.map_err(|_| StoreError::Closed)?
    }

    async fn send(&self, job: Job) -> Result<()> {
        self.inner
            .jobs
            .send(job)
            .await
            .map_err(|_| StoreError::Closed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn open_creates_the_data_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("nested").join("data");
        let store = Store::open(&dir, StoreOptions::default()).await.unwrap();
        assert!(store.data_dir().is_dir());
    }
}
