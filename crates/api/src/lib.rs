//! Wire types of the REST API and live events, as `docs/contracts/api.md` defines them. Each
//! type derives serde, `ts_rs::TS` and `utoipa::ToSchema`, so the TypeScript types and the
//! OpenAPI document come from one source.

mod error;
mod resources;
mod scalar;

pub use error::{ApiError, ErrorBody, ErrorCode};
pub use resources::{Address, InboxSummary, MessageSummary, Page};
pub use scalar::{Id, InboxName, InvalidId, Timestamp};
