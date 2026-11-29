//! One inbox with its settings: `GET` and `PATCH /api/inboxes/{inbox}`.

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::InboxSummary;

/// An inbox as the settings view shows it: the summary plus the settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct Inbox {
    #[serde(flatten)]
    pub summary: InboxSummary,
    pub settings: InboxSettings,
}

/// What can be set per inbox. A new inbox keeps 1,000 messages for 7 days, tags by
/// plus-address and has chaos off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct InboxSettings {
    /// Most messages kept. Null turns the cap off.
    pub max_messages: Option<u32>,
    /// Hours a message is kept. Null turns the cap off.
    pub max_age_hours: Option<u32>,
    /// `qa+smoke@x` tags the message `smoke`.
    pub plus_address_tags: bool,
    pub chaos: ChaosSettings,
}

/// The chaos triggers of an inbox. A null trigger is off.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct ChaosSettings {
    pub mail_from: Option<ChaosTrigger>,
    pub rcpt_to: Option<ChaosTrigger>,
    pub auth: Option<ChaosTrigger>,
}

impl ChaosSettings {
    /// The triggers by the name of their key.
    pub fn triggers(&self) -> [(&'static str, Option<ChaosTrigger>); 3] {
        [
            ("mail_from", self.mail_from),
            ("rcpt_to", self.rcpt_to),
            ("auth", self.auth),
        ]
    }

    /// Any trigger can fire. This is `chaos` in [`InboxSummary`].
    pub fn is_on(&self) -> bool {
        self.triggers()
            .iter()
            .any(|(_, trigger)| trigger.is_some_and(|trigger| trigger.probability > 0))
    }
}

/// One chaos trigger: the SMTP command fails with `code` in `probability` percent of the
/// cases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
pub struct ChaosTrigger {
    /// An SMTP error code, 400 to 599.
    #[schema(minimum = 400, maximum = 599)]
    pub code: u16,
    /// 0 to 100.
    #[schema(maximum = 100)]
    pub probability: u8,
}

/// `PATCH /api/inboxes/{inbox}`: any subset of the settings. A key that is present replaces
/// its setting, `chaos` as a whole. A key that is missing keeps it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS, ToSchema)]
#[serde(default, deny_unknown_fields)]
#[ts(optional_fields)]
pub struct InboxPatch {
    /// Null turns the cap off.
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<u32>, minimum = 1)]
    pub max_messages: Option<Option<u32>>,
    /// Null turns the cap off.
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<u32>, minimum = 1)]
    pub max_age_hours: Option<Option<u32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plus_address_tags: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chaos: Option<ChaosSettings>,
}

/// A key that is present, also when its value is null.
fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_inbox_round_trips_with_its_settings_beside_the_summary() {
        let example = json!({
            "name": "shop",
            "total": 12,
            "unread": 3,
            "latest_at": null,
            "chaos": true,
            "created_at": "2026-11-28T09:00:00.000Z",
            "settings": {
                "max_messages": 1000,
                "max_age_hours": null,
                "plus_address_tags": true,
                "chaos": {
                    "mail_from": null,
                    "rcpt_to": { "code": 451, "probability": 100 },
                    "auth": null
                }
            }
        });
        let inbox: Inbox = serde_json::from_value(example.clone()).unwrap();
        assert!(inbox.settings.chaos.is_on());
        assert_eq!(serde_json::to_value(inbox).unwrap(), example);
    }

    #[test]
    fn a_patch_tells_a_null_cap_from_a_missing_one() {
        let patch: InboxPatch = serde_json::from_value(json!({ "max_messages": null })).unwrap();
        assert_eq!(patch.max_messages, Some(None));
        assert_eq!(patch.max_age_hours, None);
        let patch: InboxPatch = serde_json::from_value(
            json!({ "chaos": { "auth": { "code": 535, "probability": 0 } } }),
        )
        .unwrap();
        let chaos = patch.chaos.unwrap();
        assert_eq!(chaos.rcpt_to, None);
        assert!(!chaos.is_on());
        assert!(serde_json::from_value::<InboxPatch>(json!({ "max_message": 5 })).is_err());
    }
}
