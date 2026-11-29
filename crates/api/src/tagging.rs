//! Tags, tag rules and release (milestone 08): `GET /api/tags`, the rules of an inbox and
//! `POST /api/messages/{id}/release`.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::{Id, Timestamp};

/// One tag and how many messages carry it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct TagCount {
    pub name: String,
    pub count: u32,
}

/// `GET /api/tags`: tags with message counts, sorted by name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct TagList {
    pub items: Vec<TagCount>,
}

/// A tag rule: mail arriving in the inbox that matches `q` gets `tags`. Rules run at ingest
/// in order, after plus-address and `X-Tags` tags.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    /// A query in the search language. Empty matches every message.
    pub q: String,
    /// Normalized like every tag name. At least one.
    pub tags: Vec<String>,
}

/// `GET` and `PUT /api/inboxes/{inbox}/rules`: the inbox's rules in the order they run. A
/// `PUT` replaces them as a whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RuleList {
    pub items: Vec<Rule>,
}

/// `POST /api/messages/{id}/release`. Each field left out takes the relay's default.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
#[serde(default, deny_unknown_fields)]
#[ts(optional_fields)]
pub struct ReleaseRequest {
    /// At most 50. Default: the envelope recipients.
    pub to: Option<Vec<String>>,
    /// Replaces the `From` header and the envelope sender, such as `QA <qa@example.test>`.
    pub from: Option<String>,
    /// Put in front of the subject.
    pub subject_prefix: Option<String>,
}

/// One release of a message, kept on it and shown in the reader.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct Release {
    pub id: Id,
    pub at: Timestamp,
    pub to: Vec<String>,
    /// The `From` the release sent, null when the message kept its own.
    pub from: Option<String>,
    pub subject_prefix: Option<String>,
    /// The relay accepted the message.
    pub ok: bool,
    /// The relay's last SMTP reply, or why it could not be reached.
    pub reply: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn release_round_trips() {
        let example = json!({
            "id": "01JDXK3M8Q2V7T5R9W4Y6Z0ABC",
            "at": "2026-11-29T14:30:00.123Z",
            "to": ["qa@example.test"],
            "from": null,
            "subject_prefix": "[staging]",
            "ok": true,
            "reply": "250 2.0.0 queued"
        });
        let release: Release = serde_json::from_value(example.clone()).unwrap();
        assert_eq!(serde_json::to_value(&release).unwrap(), example);
        let request: ReleaseRequest = serde_json::from_value(json!({})).unwrap();
        assert_eq!(request, ReleaseRequest::default());
        assert!(serde_json::from_value::<ReleaseRequest>(json!({ "cc": [] })).is_err());
    }
}
