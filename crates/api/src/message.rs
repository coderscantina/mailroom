//! One message as the reader shows it, and the bodies of the message mutations.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::extract::{Code, Link};
use crate::{Id, InboxName, MessageSummary, Release};

/// `GET /api/messages/{id}`: the summary plus the bodies, the headers, the parts tree and
/// what the SMTP session knew. Parts are cut from the raw message on read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct MessageDetail {
    #[serde(flatten)]
    pub summary: MessageSummary,
    /// The text body, decoded. Null when the message has none.
    pub text: Option<String>,
    /// The HTML body as sent, decoded. The reader shows `/html`, never this.
    pub html: Option<String>,
    /// Every header in order, RFC 2047 decoded.
    pub headers: Vec<Header>,
    /// The parts tree: one root, `0` for a multipart message and `1` for a single part.
    pub parts: Vec<Part>,
    /// Every part that is not a body, in tree order.
    pub attachments: Vec<Attachment>,
    pub envelope: Envelope,
    pub smtp_username: Option<String>,
    /// The SMTP client's address. Null for mail ingested without SMTP.
    pub client_addr: Option<String>,
    pub helo: Option<String>,
    /// Extracted links in document order.
    pub links: Vec<Link>,
    /// Extracted codes, primary first.
    pub codes: Vec<Code>,
    /// Every release of this message, oldest first.
    pub releases: Vec<Release>,
    /// The code of the first MIME defect, such as `invalid_base64`.
    pub parse_error: Option<String>,
}

/// One header line, value unfolded and decoded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct Header {
    pub name: String,
    pub value: String,
}

/// The SMTP envelope. Empty for mail ingested without SMTP and without `?to=`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct Envelope {
    pub mail_from: String,
    pub rcpt_to: Vec<String>,
}

/// One node of the parts tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct Part {
    /// The dotted MIME path as in IMAP: `1`, `2.1`, and `0` for a multipart root.
    pub part: String,
    /// Lowercase `type/subtype`.
    pub content_type: String,
    /// The declared charset, lowercased.
    pub charset: Option<String>,
    pub disposition: Option<Disposition>,
    pub filename: Option<String>,
    /// Without angle brackets.
    pub content_id: Option<String>,
    /// Decoded bytes, the sum of the children for a multipart.
    pub size: u32,
    /// Hex sha256 of the decoded bytes, null for a multipart.
    pub sha256: Option<String>,
    #[schema(no_recursion)]
    pub children: Vec<Part>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum Disposition {
    Inline,
    Attachment,
}

/// A part that is not a body: every other leaf, and each embedded message as a whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct Attachment {
    pub part: String,
    pub filename: Option<String>,
    pub content_type: String,
    pub content_id: Option<String>,
    /// Shown inside the message: it has a content id and is not marked as an attachment.
    pub inline: bool,
    pub size: u32,
    pub sha256: String,
}

/// `PATCH /api/messages`: change the read flag and the tags of the messages named by `ids` or
/// matched by `q`, never both. `q` may be empty, which selects every message, or every one in `inbox`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
#[serde(default, deny_unknown_fields)]
#[ts(optional_fields)]
pub struct MessagesPatch {
    pub ids: Option<Vec<Id>>,
    pub q: Option<String>,
    /// Limits `q` to one inbox.
    pub inbox: Option<InboxName>,
    /// The zone for dates in `q`, default `UTC`.
    pub tz: Option<String>,
    pub read: Option<bool>,
    /// Tags to add, at most 32. A message that would end up with more than 32 is refused.
    pub add_tags: Option<Vec<String>>,
    /// Tags to remove, at most 32.
    pub remove_tags: Option<Vec<String>>,
}

/// `PATCH /api/messages`: how many messages changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct Updated {
    pub updated: u32,
}

/// `DELETE /api/messages`: how many messages went.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct Deleted {
    pub deleted: u32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn detail_flattens_the_summary() {
        let example = json!({
            "id": "01JDXK3M8Q2V7T5R9W4Y6Z0ABC",
            "inbox": "shop",
            "received_at": "2026-11-29T14:30:00.123Z",
            "date": null,
            "message_id": null,
            "from": null,
            "to": [],
            "cc": [],
            "bcc": [],
            "reply_to": [],
            "subject": "Hi",
            "snippet": "Hello",
            "size": 40,
            "attachment_count": 0,
            "link_count": 0,
            "code_count": 0,
            "has_html": false,
            "read": false,
            "tags": [],
            "text": "Hello\r\n",
            "html": null,
            "headers": [{ "name": "Subject", "value": "Hi" }],
            "parts": [{
                "part": "1", "content_type": "text/plain", "charset": null, "disposition": null,
                "filename": null, "content_id": null, "size": 7, "sha256": "ab", "children": []
            }],
            "attachments": [],
            "envelope": { "mail_from": "", "rcpt_to": [] },
            "smtp_username": null,
            "client_addr": null,
            "helo": null,
            "links": [],
            "codes": [],
            "releases": [],
            "parse_error": null
        });
        let detail: MessageDetail = serde_json::from_value(example.clone()).unwrap();
        assert_eq!(serde_json::to_value(&detail).unwrap(), example);
    }

    #[test]
    fn a_patch_refuses_unknown_fields() {
        let patch: MessagesPatch =
            serde_json::from_value(json!({ "q": "", "read": true })).unwrap();
        assert_eq!(patch.read, Some(true));
        assert!(serde_json::from_value::<MessagesPatch>(json!({ "add_tag": ["x"] })).is_err());
    }
}
