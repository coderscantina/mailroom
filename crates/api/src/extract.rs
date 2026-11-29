//! Extracted links and codes, and the wait and assert shapes, from the API contract's Shapes
//! table and its Wait and assert section.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::{Id, InboxName, MessageSummary};

/// Where a link was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum LinkSource {
    /// The `href` of an `<a>` in the HTML body.
    Html,
    /// A URL in the text of a body.
    Text,
    /// A `List-Unsubscribe` URL found in no body.
    Header,
}

/// What a link is for. `verify`, `reset` and `magic` need a token in the URL.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    Verify,
    Reset,
    Magic,
    Unsubscribe,
    Other,
}

impl LinkKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Verify => "verify",
            Self::Reset => "reset",
            Self::Magic => "magic",
            Self::Unsubscribe => "unsubscribe",
            Self::Other => "other",
        }
    }

    /// The kinds a primary link can have.
    pub fn finishes_a_flow(self) -> bool {
        matches!(self, Self::Verify | Self::Reset | Self::Magic)
    }
}

/// One extracted link. The URL is exactly as sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct Link {
    pub url: String,
    /// The anchor text, `""` for links from text and headers.
    pub text: String,
    pub source: LinkSource,
    pub kind: LinkKind,
    /// The first `verify`, `reset` or `magic` link. At most one per message.
    pub primary: bool,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS, ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    Low,
    High,
}

/// One extracted one-time code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct Code {
    pub value: String,
    pub confidence: Confidence,
    /// The first `high` code, or the first code when none is `high`.
    pub primary: bool,
}

/// `GET /api/messages/{id}/links`: links in document order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct LinkList {
    pub items: Vec<Link>,
}

/// `GET /api/messages/{id}/codes`: codes, primary first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct CodeList {
    pub items: Vec<Code>,
}

/// The `extract` parameter of a wait: only messages with a primary code or link count.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Extract {
    #[default]
    None,
    Code,
    Link,
}

/// `GET /api/wait`: exactly `count` messages, oldest first, and the primary code and link of
/// the last one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct WaitResult {
    pub messages: Vec<MessageSummary>,
    pub code: Option<String>,
    pub link: Option<String>,
}

/// What an assert checks. `"none"` and `"has_code"` are strings, the rest objects with one key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Expect {
    /// No message matches.
    None,
    /// Exactly this many messages match.
    Count(u32),
    /// The newest matching message has a primary code.
    HasCode,
    /// The newest matching message has a link of this kind.
    HasLinkKind(LinkKind),
    /// The newest matching message's subject contains the text, case-insensitive.
    SubjectContains(String),
    /// The newest matching message's text, or its HTML as text, contains the text,
    /// case-insensitive.
    BodyContains(String),
}

/// `POST /api/assert`. `q`, `tz` and `since` work as in a wait, `since` defaulting to `0`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct AssertRequest {
    pub inbox: InboxName,
    #[serde(default)]
    #[ts(optional)]
    pub q: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub tz: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    #[schema(example = "0")]
    pub since: Option<String>,
    /// How long to watch, such as `5s`. Default `0s`, at most 120 s.
    #[serde(default)]
    #[ts(optional)]
    #[schema(example = "5s")]
    pub within: Option<String>,
    pub expect: Expect,
}

/// The verdict of an assert. `reason` names the expectation and what was found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct AssertResult {
    pub pass: bool,
    pub reason: String,
    /// Messages that match `q`.
    pub matched: u32,
    /// The message the expectation was judged on.
    pub message_id: Option<Id>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn expect_reads_every_form_of_the_contract() {
        let forms = [
            (json!("none"), Expect::None),
            (json!({ "count": 2 }), Expect::Count(2)),
            (json!("has_code"), Expect::HasCode),
            (
                json!({ "has_link_kind": "reset" }),
                Expect::HasLinkKind(LinkKind::Reset),
            ),
            (
                json!({ "subject_contains": "Reset" }),
                Expect::SubjectContains("Reset".into()),
            ),
            (
                json!({ "body_contains": "expires" }),
                Expect::BodyContains("expires".into()),
            ),
        ];
        for (wire, expect) in forms {
            assert_eq!(
                serde_json::from_value::<Expect>(wire.clone()).unwrap(),
                expect
            );
            assert_eq!(serde_json::to_value(&expect).unwrap(), wire);
        }
    }

    #[test]
    fn links_and_codes_serialize_as_the_contract_names_them() {
        let link = Link {
            url: "https://acme.test/reset/abc".into(),
            text: "Reset".into(),
            source: LinkSource::Html,
            kind: LinkKind::Reset,
            primary: true,
        };
        assert_eq!(
            serde_json::to_value(&link).unwrap(),
            json!({ "url": "https://acme.test/reset/abc", "text": "Reset", "source": "html", "kind": "reset", "primary": true })
        );
        let code = Code {
            value: "482913".into(),
            confidence: Confidence::High,
            primary: true,
        };
        assert_eq!(
            serde_json::to_value(&code).unwrap(),
            json!({ "value": "482913", "confidence": "high", "primary": true })
        );
    }
}
