//! Resource shapes from the API contract's Shapes table. A field that can be `null` there is
//! an `Option` here and is always sent, as `null` when empty.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::{Id, InboxName, Timestamp};

/// One mail address. `name` is null when the header gives none; `address` is as written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct Address {
    pub name: Option<String>,
    pub address: String,
}

/// An inbox in the sidebar list, `GET /api/inboxes`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct InboxSummary {
    pub name: InboxName,
    pub total: u32,
    pub unread: u32,
    /// When the newest message arrived, null for an empty inbox.
    pub latest_at: Option<Timestamp>,
    /// Any chaos trigger is on.
    pub chaos: bool,
    pub created_at: Timestamp,
}

/// `GET /api/inboxes`: every inbox, sorted by name, not paginated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct InboxList {
    pub items: Vec<InboxSummary>,
}

/// A message in a list, and the data of the `message.added` event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct MessageSummary {
    pub id: Id,
    pub inbox: InboxName,
    pub received_at: Timestamp,
    /// The `Date` header in UTC, null when missing or unparseable.
    pub date: Option<Timestamp>,
    /// Without angle brackets.
    pub message_id: Option<String>,
    pub from: Option<Address>,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    /// The `Bcc` header, then envelope recipients in none of To, Cc and Bcc.
    pub bcc: Vec<Address>,
    pub reply_to: Vec<Address>,
    /// Empty when the message has none.
    pub subject: String,
    /// At most 200 characters of body text.
    pub snippet: String,
    /// The raw message in bytes.
    pub size: u32,
    pub attachment_count: u32,
    pub link_count: u32,
    pub code_count: u32,
    pub has_html: bool,
    pub read: bool,
    pub tags: Vec<String>,
}

/// One page of a cursor-paginated list, newest first. `next_cursor` is the id to pass as
/// `before` for the next page, null on the last one. `total` counts every match across pages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next_cursor: Option<Id>,
    pub total: u32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn round_trip<T: Serialize + serde::de::DeserializeOwned>(example: Value) {
        let parsed: T = serde_json::from_value(example.clone()).unwrap();
        assert_eq!(serde_json::to_value(&parsed).unwrap(), example);
    }

    #[test]
    fn address_round_trips() {
        round_trip::<Address>(json!({ "name": "Alice Shop", "address": "alice@shop.test" }));
        round_trip::<Address>(json!({ "name": null, "address": "bob@shop.test" }));
    }

    #[test]
    fn inbox_summary_round_trips() {
        round_trip::<InboxSummary>(json!({
            "name": "shop",
            "total": 12,
            "unread": 3,
            "latest_at": "2026-11-29T14:30:00.123Z",
            "chaos": false,
            "created_at": "2026-11-28T09:00:00.000Z"
        }));
    }

    #[test]
    fn message_summary_page_round_trips() {
        round_trip::<Page<MessageSummary>>(json!({
            "items": [{
                "id": "01JDXK3M8Q2V7T5R9W4Y6Z0ABC",
                "inbox": "shop",
                "received_at": "2026-11-29T14:30:00.123Z",
                "date": null,
                "message_id": "abc@shop.test",
                "from": { "name": "Shop", "address": "noreply@shop.test" },
                "to": [{ "name": null, "address": "bob@example.test" }],
                "cc": [],
                "bcc": [],
                "reply_to": [],
                "subject": "Reset your password",
                "snippet": "Your code is 482913",
                "size": 51200,
                "attachment_count": 0,
                "link_count": 1,
                "code_count": 1,
                "has_html": true,
                "read": false,
                "tags": ["checkout"]
            }],
            "next_cursor": null,
            "total": 1
        }));
    }
}
