//! Scalar wire values: times, ids and inbox names.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use ts_rs::TS;
use utoipa::ToSchema;

/// A moment in time. On the wire it is RFC 3339 in UTC with millisecond precision, such as
/// `2026-11-29T14:30:00.123Z`. Wraps `jiff::Timestamp` because ts-rs and utoipa only know
/// jiff 0.2. Construction truncates to whole milliseconds, so a value survives a round trip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, TS, ToSchema)]
#[ts(type = "string")]
#[schema(value_type = String, format = DateTime, example = "2026-11-29T14:30:00.123Z")]
pub struct Timestamp(jiff::Timestamp);

impl Timestamp {
    /// Unix milliseconds. Out of jiff's range (about ±9999 years) saturates at its bounds.
    pub fn from_millis(ms: i64) -> Self {
        let ms = ms.clamp(
            jiff::Timestamp::MIN.as_millisecond(),
            jiff::Timestamp::MAX.as_millisecond(),
        );
        Self(jiff::Timestamp::from_millisecond(ms).expect("clamped to jiff's range"))
    }

    pub fn as_millis(self) -> i64 {
        self.0.as_millisecond()
    }

    pub fn as_jiff(self) -> jiff::Timestamp {
        self.0
    }
}

impl From<jiff::Timestamp> for Timestamp {
    fn from(ts: jiff::Timestamp) -> Self {
        Self::from_millis(ts.as_millisecond())
    }
}

impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:.3}", self.0)
    }
}

impl FromStr for Timestamp {
    type Err = jiff::Error;

    /// Any RFC 3339 instant, with any offset. The result is in UTC.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        s.parse::<jiff::Timestamp>().map(Self::from)
    }
}

impl Serialize for Timestamp {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Timestamp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

/// A message id: a ULID, sortable by arrival. Written in uppercase, accepted in any case.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS, ToSchema,
)]
#[ts(type = "string")]
#[schema(value_type = String, example = "01JDXK3M8Q2V7T5R9W4Y6Z0ABC")]
pub struct Id(ulid::Ulid);

/// A string that is not a ULID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidId;

impl fmt::Display for InvalidId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not a message id (a 26-character ULID)")
    }
}

impl std::error::Error for InvalidId {}

impl Id {
    pub fn from_ulid(ulid: ulid::Ulid) -> Self {
        Self(ulid)
    }

    pub fn as_ulid(self) -> ulid::Ulid {
        self.0
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

impl FromStr for Id {
    type Err = InvalidId;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        ulid::Ulid::from_string(s).map(Self).map_err(|_| InvalidId)
    }
}

/// A normalized inbox name: lowercase `[a-z0-9][a-z0-9-_.]{0,62}`, per the mail model's inbox
/// routing. Deserializing normalizes, so `"Shop Frontend"` reads as `shop-frontend`, and a
/// name that normalizes to nothing is an error.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, TS, ToSchema)]
#[serde(transparent)]
#[ts(type = "string")]
#[schema(value_type = String, example = "shop")]
pub struct InboxName(String);

impl InboxName {
    const MAX_LEN: usize = 63;

    /// The inbox every message without another name lands in.
    pub fn default_inbox() -> Self {
        Self("default".to_owned())
    }

    /// Trims and lowercases, replaces every character outside `[a-z0-9-_.]` with `-`, drops
    /// leading `-`, `.` and `_`, and cuts at 63 characters. `None` when nothing is left, so
    /// the caller falls back to the next source.
    pub fn normalize(raw: &str) -> Option<Self> {
        let mapped: String = raw
            .trim()
            .chars()
            .flat_map(char::to_lowercase)
            .map(|c| match c {
                'a'..='z' | '0'..='9' | '-' | '_' | '.' => c,
                _ => '-',
            })
            .collect();
        let name: String = mapped
            .trim_start_matches(['-', '.', '_'])
            .chars()
            .take(Self::MAX_LEN)
            .collect();
        (!name.is_empty()).then_some(Self(name))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for InboxName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for InboxName {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
        Self::normalize(&raw)
            .ok_or_else(|| serde::de::Error::custom("inbox name is empty after normalizing"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamp_round_trips_with_milliseconds() {
        let ts: Timestamp = serde_json::from_str(r#""2026-11-29T14:30:00.123Z""#).unwrap();
        assert_eq!(
            serde_json::to_string(&ts).unwrap(),
            r#""2026-11-29T14:30:00.123Z""#
        );
        let whole: Timestamp = serde_json::from_str(r#""2026-11-29T15:30:00+01:00""#).unwrap();
        assert_eq!(whole.to_string(), "2026-11-29T14:30:00.000Z");
        let fine: Timestamp = "2026-11-29T14:30:00.123456Z".parse().unwrap();
        assert_eq!(fine, ts);
    }

    #[test]
    fn id_reads_any_case_and_writes_uppercase() {
        let id: Id = serde_json::from_str(r#""01jdxk3m8q2v7t5r9w4y6z0abc""#).unwrap();
        assert_eq!(
            serde_json::to_string(&id).unwrap(),
            r#""01JDXK3M8Q2V7T5R9W4Y6Z0ABC""#
        );
        assert!("not-an-id".parse::<Id>().is_err());
    }

    #[test]
    fn inbox_name_normalizes_like_an_smtp_username() {
        fn name(raw: &str) -> Option<String> {
            InboxName::normalize(raw).map(|n| n.0)
        }
        assert_eq!(name("Shop Frontend").as_deref(), Some("shop-frontend"));
        assert_eq!(name("  ._-Shop  ").as_deref(), Some("shop"));
        assert_eq!(name("a.b_c-d").as_deref(), Some("a.b_c-d"));
        assert_eq!(name(&"x".repeat(80)).map(|n| n.len()), Some(63));
        assert_eq!(name("---"), None);
        assert_eq!(name("   "), None);
        let parsed: InboxName = serde_json::from_str(r#""Shop""#).unwrap();
        assert_eq!(serde_json::to_string(&parsed).unwrap(), r#""shop""#);
        assert!(serde_json::from_str::<InboxName>(r#""--""#).is_err());
    }
}
