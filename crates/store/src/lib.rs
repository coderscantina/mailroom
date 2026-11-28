//! SQLite storage: schema and migrations, the single writer, FTS search, retention and the
//! disk reserve guard. Milestone 02 owns it; the signatures here are what the server and the
//! HTTP layer call. The store has no clock: callers pass every time it needs.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use jiff::tz::TimeZone;
use mailroom_api::{Id, InboxName, InboxSummary, MessageSummary, Page, Timestamp};

/// Limits the store enforces.
#[derive(Debug, Clone)]
pub struct StoreOptions {
    /// Free disk the data dir keeps. Below it, `commit` returns [`StoreError::InsufficientStorage`].
    pub disk_reserve_bytes: u64,
}

impl Default for StoreOptions {
    fn default() -> Self {
        Self {
            disk_reserve_bytes: 1024 * 1024 * 1024,
        }
    }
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

/// One received message, routed to its inbox, ready to commit.
#[derive(Debug, Clone)]
pub struct IngestedMessage {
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
    #[error("storage I/O failed: {0}")]
    Io(#[from] std::io::Error),
    /// A part milestone 02 has not built yet.
    #[error("not implemented yet: {0}")]
    Unimplemented(&'static str),
}

pub type Result<T, E = StoreError> = std::result::Result<T, E>;

/// The message store of one data dir. Cheap to clone and shared by every task.
#[derive(Debug, Clone)]
pub struct Store {
    data_dir: PathBuf,
    #[expect(dead_code, reason = "milestone 02 enforces the reserve")]
    options: StoreOptions,
}

impl Store {
    /// Opens the store in `data_dir`, creating the directory when it is missing.
    pub async fn open(data_dir: impl Into<PathBuf>, options: StoreOptions) -> Result<Self> {
        let data_dir = data_dir.into();
        tokio::fs::create_dir_all(&data_dir).await?;
        Ok(Self { data_dir, options })
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// All inboxes, sorted by name.
    pub async fn inboxes(&self) -> Result<Vec<InboxSummary>> {
        Err(StoreError::Unimplemented("inboxes"))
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
        let _ = (inbox, search, before, limit);
        Err(StoreError::Unimplemented("messages"))
    }

    /// Parses, stores and commits one message. It returns only after the commit, so SMTP
    /// may answer 250 then. Creates the inbox on first use.
    pub async fn commit(&self, message: IngestedMessage) -> Result<Committed> {
        let _ = message;
        Err(StoreError::Unimplemented("commit"))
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
