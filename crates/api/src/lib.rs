//! Wire types of the REST API and live events, as `docs/contracts/api.md` defines them. Each
//! type derives serde, `ts_rs::TS` and `utoipa::ToSchema`, so the TypeScript types and the
//! OpenAPI document come from one source. [`export`] writes both.

pub mod check;
mod error;
pub mod events;
pub mod export;
pub mod extract;
mod inbox;
mod message;
mod resources;
mod scalar;
mod server;
mod tagging;

pub use error::{ApiError, ErrorBody, ErrorCode};
pub use inbox::{ChaosSettings, ChaosTrigger, Inbox, InboxPatch, InboxSettings};
pub use message::{
    Attachment, Deleted, Disposition, Envelope, Header, MessageDetail, MessagesPatch, Part, Updated,
};
pub use resources::{Address, InboxList, InboxSummary, MessageSummary, Page};
pub use scalar::{Id, InboxName, InvalidId, Timestamp};
pub use server::{
    Health, HealthStatus, HttpInfo, Info, RelayInfo, SessionRequest, SmtpInfo, TlsMode,
};
pub use tagging::{Release, ReleaseRequest, Rule, RuleList, TagCount, TagList};
