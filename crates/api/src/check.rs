//! The HTML check and the link check from the API contract's Shapes table, with the fields
//! milestone 09 adds: the pass verdict and per-client scores of the HTML check, and the
//! redirects and error codes of the link check.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::Timestamp;

/// How bad an HTML check issue is.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS, ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Some clients do not support the feature.
    Error,
    /// Some clients support the feature only in part.
    Warning,
}

/// One feature of the message that some clients lack. A feature that some clients do not
/// support and others support in part gives two issues, an error and a warning.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct HtmlIssue {
    /// The caniemail slug, such as `css-display-flex`. Its page is
    /// `https://www.caniemail.com/features/<feature>/`.
    #[schema(example = "css-display-flex")]
    pub feature: String,
    #[schema(example = "display:flex")]
    pub title: String,
    pub severity: Severity,
    /// The clients this issue is about, such as `Outlook Windows`, in caniemail's order.
    pub clients: Vec<String>,
    /// The first line of the HTML body that uses the feature, counting from 1.
    pub line: Option<u32>,
}

/// How well one client supports the features the message uses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct ClientScore {
    #[schema(example = "Outlook Windows")]
    pub client: String,
    pub score: u8,
    /// Features this client does not support.
    pub unsupported: Vec<String>,
    /// Features this client supports in part.
    pub partial: Vec<String>,
}

/// `GET /api/messages/{id}/html-check`: the HTML body against caniemail.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct HtmlCheck {
    /// The caniemail commit the support data comes from.
    pub dataset_revision: String,
    /// The share of supported features over every client caniemail tested, 0 to 100. A
    /// feature with partial support counts half, an untested one not at all.
    pub score: u8,
    /// The score is at least 75, the line the reader shows as "Checks pass".
    pub pass: bool,
    /// Features caniemail knows that the message uses.
    pub features: u32,
    /// Errors first, then the issues that reach the most clients.
    pub issues: Vec<HtmlIssue>,
    /// Every tested client, the one with the most unsupported features first.
    pub clients: Vec<ClientScore>,
}

/// Why a link could not be checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum LinkError {
    /// No answer within 5 s, or the check ran out of its 30 s.
    Timeout,
    /// The host name does not resolve.
    Dns,
    /// The connection was refused or dropped.
    Connect,
    /// The TLS handshake or the certificate failed.
    Tls,
    /// More than 5 redirects.
    TooManyRedirects,
    /// Not an `http` or `https` URL that a request can be made to.
    InvalidUrl,
    /// The server's answer was not valid HTTP.
    Protocol,
}

/// One redirect on the way to a link's final answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct Redirect {
    #[schema(example = 301)]
    pub status: u16,
    /// Where the redirect points, resolved against the URL that answered.
    pub url: String,
}

/// The result for one link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct LinkCheck {
    pub url: String,
    /// The final answer is a 2xx.
    pub ok: bool,
    /// The status of the final answer.
    pub status: Option<u16>,
    /// The URL that gave the final answer, when it differs from `url`.
    pub final_url: Option<String>,
    /// The redirects followed, in order.
    pub redirects: Vec<Redirect>,
    pub error: Option<LinkError>,
    /// A one-time link (`verify`, `reset` or `magic`) that was not requested, because
    /// requesting it can use it up. `ok` is false and nothing else is set. Ask with
    /// `include_one_time` to check it.
    #[serde(default)]
    pub skipped: bool,
    /// Time from the first request to the final answer.
    pub ms: u32,
}

/// `GET` and `POST /api/messages/{id}/link-check`: one result per distinct link, in document
/// order. `checked_at` is null and `items` empty until the user runs the check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct LinkCheckList {
    pub items: Vec<LinkCheck>,
    pub checked_at: Option<Timestamp>,
}
