//! What Mailroom makes of a message: MIME parsing, the stored summary, text lines, tags,
//! release and the search language. The rules are in `docs/contracts/mail-model.md`, and the
//! fixture corpus in `fixtures/mail` holds one expected result per rule.

pub mod check;
mod decode;
mod extract;
mod params;
mod parse;
pub mod release;
pub mod search;
mod tags;
mod text;

pub use extract::Extracted;

pub use parse::{Attachment, Disposition, Ingest, Mail, ParseError, Part, PartBody};
pub use tags::{MAX_TAGS, merge_tags, normalize_tag, normalize_tags};
pub use text::{html_lines, text_lines};
