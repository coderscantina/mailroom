//! Wait and assert (API contract, "Wait and assert"). Both run on the live hub, never by
//! polling: they subscribe first, then read the store, then check each burst of new mail in
//! the inbox, so nothing committed in between is missed. REST calls these, and the MCP tools
//! and the CLI can call them the same way.

use std::time::Duration;

use jiff::tz::{Offset, TimeZone};
use mailroom_api::extract::{AssertResult, Expect, Extract, WaitResult};
use mailroom_api::{Id, InboxName, Timestamp};
use mailroom_store::{Match, Order, Search, Since, StoreError, Window};
use tokio::sync::broadcast::error::{RecvError, TryRecvError};
use tokio::time::Instant;

use crate::hub::{Event, Published};
use crate::state::State;

/// The longest `timeout` of a wait and `within` of an assert.
pub const MAX_WAIT: Duration = Duration::from_secs(120);
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);
pub const MAX_COUNT: u32 = 100;

/// Why a wait or assert did not answer. An invalid `q` is a [`StoreError::InvalidQuery`],
/// raised by the first store read, before anything waits.
#[derive(Debug)]
pub enum WaitError {
    /// A parameter is malformed or over its limit.
    Invalid {
        field: &'static str,
        message: String,
    },
    /// The timeout ran out, or the server shut down first.
    Timeout {
        matched: u32,
        count: u32,
        timeout_ms: u64,
    },
    Store(StoreError),
}

impl From<StoreError> for WaitError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

fn invalid(field: &'static str, message: impl Into<String>) -> WaitError {
    WaitError::Invalid {
        field,
        message: message.into(),
    }
}

/// `since` as a client writes it, resolved against the store when the wait starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SinceArg {
    /// Messages that arrive after the request.
    Now,
    /// Messages from this far back.
    Ago(Duration),
    Window(Since),
}

impl SinceArg {
    /// `now`, `0`, a duration such as `2m`, a message id or an RFC 3339 time.
    pub fn parse(raw: &str) -> Result<Self, WaitError> {
        let raw = raw.trim();
        if raw.eq_ignore_ascii_case("now") {
            return Ok(Self::Now);
        }
        if raw == "0" {
            return Ok(Self::Window(Since::All));
        }
        if let Some(ago) = duration(raw, false) {
            return Ok(Self::Ago(ago));
        }
        if let Ok(id) = raw.parse::<Id>() {
            return Ok(Self::Window(Since::After(id)));
        }
        if let Ok(at) = raw.parse::<Timestamp>() {
            return Ok(Self::Window(Since::From(at)));
        }
        Err(invalid(
            "since",
            format!(
                "`since` is `now`, `0`, a duration like `2m`, a message id or an RFC 3339 time, not `{raw}`."
            ),
        ))
    }
}

/// A duration with a unit: `500ms`, `10s`, `2m`, `1h`, `3d`, `1w`. A bare number is seconds
/// when `bare_seconds` is set.
pub fn duration(raw: &str, bare_seconds: bool) -> Option<Duration> {
    let raw = raw.trim().to_ascii_lowercase();
    let digits = raw.bytes().take_while(u8::is_ascii_digit).count();
    let number: u64 = raw[..digits].parse().ok()?;
    let unit_ms: u64 = match &raw[digits..] {
        "" if bare_seconds => 1000,
        "ms" => 1,
        "s" => 1000,
        "m" => 60_000,
        "h" => 3_600_000,
        "d" => 86_400_000,
        "w" => 604_800_000,
        _ => return None,
    };
    number.checked_mul(unit_ms).map(Duration::from_millis)
}

/// A wait or assert duration: at most 120 s.
pub fn limited_duration(raw: &str, field: &'static str) -> Result<Duration, WaitError> {
    let parsed = duration(raw, true).ok_or_else(|| {
        invalid(
            field,
            format!("`{field}` is a duration like `500ms`, `10s` or `2m`, not `{raw}`."),
        )
    })?;
    if parsed > MAX_WAIT {
        return Err(invalid(field, format!("`{field}` is at most 120s.")));
    }
    Ok(parsed)
}

/// `tz`: an IANA zone such as `Europe/Vienna`, a fixed offset such as `+01:00`, or `UTC`.
pub fn time_zone(raw: Option<&str>) -> Result<TimeZone, WaitError> {
    let Some(raw) = raw.map(str::trim).filter(|raw| !raw.is_empty()) else {
        return Ok(TimeZone::UTC);
    };
    if raw.eq_ignore_ascii_case("utc") || raw.eq_ignore_ascii_case("z") {
        return Ok(TimeZone::UTC);
    }
    if let Some(offset) = fixed_offset(raw) {
        return Ok(TimeZone::fixed(offset));
    }
    TimeZone::get(raw).map_err(|_| {
        invalid(
            "tz",
            format!(
                "`tz` is an IANA zone like `Europe/Vienna` or an offset like `+01:00`, not `{raw}`."
            ),
        )
    })
}

fn fixed_offset(raw: &str) -> Option<Offset> {
    let sign = match raw.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let (hours, minutes) = raw[1..].split_once(':').unwrap_or((&raw[1..], "0"));
    let (hours, minutes): (i32, i32) = (hours.parse().ok()?, minutes.parse().ok()?);
    if hours > 23 || minutes > 59 {
        return None;
    }
    Offset::from_seconds(sign * (hours * 3600 + minutes * 60)).ok()
}

/// A validated `GET /api/wait`.
#[derive(Debug, Clone)]
pub struct WaitRequest {
    pub inbox: InboxName,
    pub q: String,
    pub tz: TimeZone,
    pub since: SinceArg,
    /// 1 to [`MAX_COUNT`].
    pub count: u32,
    pub timeout: Duration,
    pub extract: Extract,
}

/// Holds until `count` messages match, then returns them oldest first with the primary
/// code and link of the last one. Fails with [`WaitError::Timeout`] when time runs out.
pub async fn wait(state: &State, request: WaitRequest) -> Result<WaitResult, WaitError> {
    let deadline = Instant::now() + request.timeout;
    let (watch, mut events) = Watch::start(
        state,
        &request.inbox,
        &request.q,
        &request.tz,
        request.since,
    )
    .await?;
    let window = Window {
        extract: request.extract,
        ..watch.window
    };
    let count = request.count;
    let mut found = watch.check(state, &window, count).await?;
    while (found.len() as u32) < count {
        let burst = tokio::select! {
            burst = next_burst(&mut events, &request.inbox) => burst,
            () = tokio::time::sleep_until(deadline) => None,
            () = state.shutdown.wait() => None,
        };
        let Some(burst) = burst else {
            return Err(WaitError::Timeout {
                matched: found.len() as u32,
                count,
                timeout_ms: request.timeout.as_millis() as u64,
            });
        };
        match burst {
            // Fell behind the hub: read everything in the window again.
            Burst::Lagged => found = watch.check(state, &window, count).await?,
            Burst::Added(first, last) => {
                let between = Window {
                    between: Some((first, last)),
                    ..window
                };
                for new in watch.check(state, &between, count).await? {
                    if !found.iter().any(|known| known.summary.id == new.summary.id) {
                        found.push(new);
                    }
                }
            }
        }
    }
    found.sort_by_key(|found| found.summary.id);
    found.truncate(count as usize);
    let last = found.last();
    Ok(WaitResult {
        code: last.and_then(|last| last.primary_code.clone()),
        link: last.and_then(|last| last.primary_link.clone()),
        messages: found.into_iter().map(|found| found.summary).collect(),
    })
}

/// A validated `POST /api/assert`.
#[derive(Debug, Clone)]
pub struct AssertRequest {
    pub inbox: InboxName,
    pub q: String,
    pub tz: TimeZone,
    pub since: SinceArg,
    /// 0 judges once, now.
    pub within: Duration,
    pub expect: Expect,
}

/// Checks one expectation. `none` and `count` watch the whole window and fail as soon as too
/// many messages match. The message forms wait for a first match, then judge the newest.
pub async fn assert(state: &State, request: AssertRequest) -> Result<AssertResult, WaitError> {
    let deadline = Instant::now() + request.within;
    let (watch, mut events) = Watch::start(
        state,
        &request.inbox,
        &request.q,
        &request.tz,
        request.since,
    )
    .await?;
    let judge = Judge {
        request: &request,
        watch: &watch,
    };
    loop {
        let matched = judge.matched(state).await?;
        let over = match request.expect {
            Expect::None => matched > 0,
            Expect::Count(count) => matched > count,
            _ => matched > 0,
        };
        let ended = request.within.is_zero() || Instant::now() >= deadline;
        if over || ended {
            return judge.verdict(state, matched).await;
        }
        let burst = tokio::select! {
            burst = next_burst(&mut events, &request.inbox) => burst,
            () = tokio::time::sleep_until(deadline) => None,
            () = state.shutdown.wait() => None,
        };
        if burst.is_none() {
            let matched = judge.matched(state).await?;
            return judge.verdict(state, matched).await;
        }
    }
}

type Events = tokio::sync::broadcast::Receiver<std::sync::Arc<Published>>;

/// A started watch on one inbox: its query and the window the request asked for.
struct Watch {
    inbox: InboxName,
    q: String,
    tz: TimeZone,
    window: Window,
}

impl Watch {
    /// Resolves `since`, then subscribes to the hub. `now` reads the inbox's newest message first, so a
    /// message committed while the watch starts is after it and still counts.
    async fn start(
        state: &State,
        inbox: &InboxName,
        q: &str,
        tz: &TimeZone,
        since: SinceArg,
    ) -> Result<(Self, Events), WaitError> {
        let since = match since {
            SinceArg::Window(since) => since,
            SinceArg::Ago(ago) => {
                let millis = i64::try_from(ago.as_millis()).unwrap_or(i64::MAX);
                Since::From(Timestamp::from_millis(
                    state.clock.now().as_millis().saturating_sub(millis),
                ))
            }
            SinceArg::Now => {
                let newest = state
                    .store
                    .matches(inbox, &search(state, "", tz), &all(), Order::Newest, 1)
                    .await?;
                newest
                    .first()
                    .map_or(Since::All, |newest| Since::After(newest.summary.id))
            }
        };
        let watch = Self {
            inbox: inbox.clone(),
            q: q.to_owned(),
            tz: tz.clone(),
            window: Window { since, ..all() },
        };
        Ok((watch, state.hub.subscribe()))
    }

    async fn check(
        &self,
        state: &State,
        window: &Window,
        limit: u32,
    ) -> Result<Vec<Match>, WaitError> {
        let search = search(state, &self.q, &self.tz);
        Ok(state
            .store
            .matches(&self.inbox, &search, window, Order::Oldest, limit)
            .await?)
    }
}

fn all() -> Window {
    Window {
        since: Since::All,
        between: None,
        extract: Extract::None,
    }
}

fn search(state: &State, q: &str, tz: &TimeZone) -> Search {
    Search {
        q: q.to_owned(),
        tz: tz.clone(),
        now: state.clock.now(),
    }
}

enum Burst {
    /// New messages in the inbox, the first and last id of the burst.
    Added(Id, Id),
    Lagged,
}

/// Waits for the next `message.added` in `inbox` and takes every event already queued
/// behind it, so a burst of mail costs one store read. `None` when the hub is gone.
async fn next_burst(events: &mut Events, inbox: &InboxName) -> Option<Burst> {
    let added = |published: &Published| match &published.event {
        Event::MessageAdded(summary) if &summary.inbox == inbox => Some(summary.id),
        _ => None,
    };
    let (mut first, mut last) = loop {
        match events.recv().await {
            Ok(published) => {
                if let Some(id) = added(&published) {
                    break (id, id);
                }
            }
            Err(RecvError::Lagged(_)) => return Some(Burst::Lagged),
            Err(RecvError::Closed) => return None,
        }
    };
    loop {
        match events.try_recv() {
            Ok(published) => {
                if let Some(id) = added(&published) {
                    first = first.min(id);
                    last = last.max(id);
                }
            }
            Err(TryRecvError::Lagged(_)) => return Some(Burst::Lagged),
            Err(TryRecvError::Empty | TryRecvError::Closed) => {
                return Some(Burst::Added(first, last));
            }
        }
    }
}

/// Counts and judges for one assert.
struct Judge<'a> {
    request: &'a AssertRequest,
    watch: &'a Watch,
}

impl Judge<'_> {
    async fn matched(&self, state: &State) -> Result<u32, WaitError> {
        let search = search(state, &self.watch.q, &self.watch.tz);
        Ok(state
            .store
            .count_matches(&self.watch.inbox, &search, &self.watch.window)
            .await?)
    }

    async fn newest(&self, state: &State, limit: u32) -> Result<Vec<Match>, WaitError> {
        let search = search(state, &self.watch.q, &self.watch.tz);
        Ok(state
            .store
            .matches(
                &self.watch.inbox,
                &search,
                &self.watch.window,
                Order::Newest,
                limit,
            )
            .await?)
    }

    /// The verdict, with a reason that names the expectation and what was found.
    async fn verdict(&self, state: &State, matched: u32) -> Result<AssertResult, WaitError> {
        let request = self.request;
        let scope = scope(request);
        let result = |pass: bool, reason: String, message_id: Option<Id>| AssertResult {
            pass,
            reason,
            matched,
            message_id,
        };
        match &request.expect {
            Expect::None => {
                let newest = self.newest(state, 3).await?;
                let found = match matched {
                    0 => "none".to_owned(),
                    _ => format!("{matched} ({})", ids(&newest, matched)),
                };
                Ok(result(
                    matched == 0,
                    format!("expected no message{scope}, found {found}"),
                    newest.first().map(|newest| newest.summary.id),
                ))
            }
            Expect::Count(count) => Ok(result(
                matched == *count,
                format!(
                    "expected {count} {}{scope}, found {matched}",
                    if *count == 1 { "message" } else { "messages" }
                ),
                None,
            )),
            expect => {
                let Some(newest) = self.newest(state, 1).await?.into_iter().next() else {
                    let found = match request.within.is_zero() {
                        true => "found none",
                        false => "none arrived",
                    };
                    return Ok(result(
                        false,
                        format!("expected a message{scope}, {found}"),
                        None,
                    ));
                };
                let id = newest.summary.id;
                let (pass, wanted, found) = self.judge_message(state, expect, &newest).await?;
                Ok(result(
                    pass,
                    format!("expected {wanted} in the newest message{scope}, found {found}"),
                    Some(id),
                ))
            }
        }
    }

    /// Whether the newest match meets a message form, what was expected and what was found.
    async fn judge_message(
        &self,
        state: &State,
        expect: &Expect,
        newest: &Match,
    ) -> Result<(bool, String, String), WaitError> {
        let id = newest.summary.id;
        Ok(match expect {
            Expect::HasCode => (
                newest.primary_code.is_some(),
                "a code".to_owned(),
                newest
                    .primary_code
                    .clone()
                    .unwrap_or_else(|| "none".to_owned()),
            ),
            Expect::HasLinkKind(kind) => {
                let links = state
                    .store
                    .extraction(id)
                    .await?
                    .map(|extracted| extracted.links)
                    .unwrap_or_default();
                let mut kinds: Vec<&str> = Vec::new();
                for link in &links {
                    if !kinds.contains(&link.kind.as_str()) {
                        kinds.push(link.kind.as_str());
                    }
                }
                let found = match kinds.is_empty() {
                    true => "no links".to_owned(),
                    false => format!("links of kind {}", kinds.join(", ")),
                };
                (
                    links.iter().any(|link| link.kind == *kind),
                    format!("a link of kind {}", kind.as_str()),
                    found,
                )
            }
            Expect::SubjectContains(text) => (
                contains(&newest.summary.subject, text),
                format!("a subject containing \"{text}\""),
                format!("\"{}\"", newest.summary.subject),
            ),
            Expect::BodyContains(text) => {
                let (body, html) = state.store.body_text(id).await?.unwrap_or_default();
                let pass = contains(&body, text) || contains(&html, text);
                let found = match pass {
                    true => "it",
                    false => "a body without it",
                };
                (
                    pass,
                    format!("a body containing \"{text}\""),
                    found.to_owned(),
                )
            }
            Expect::None | Expect::Count(_) => unreachable!("judged as counts"),
        })
    }
}

/// ` matching "q" in inbox "shop"`, plus ` within 5s` for a window.
fn scope(request: &AssertRequest) -> String {
    let mut scope = String::new();
    if !request.q.trim().is_empty() {
        scope.push_str(&format!(" matching \"{}\"", request.q));
    }
    scope.push_str(&format!(" in inbox \"{}\"", request.inbox));
    if !request.within.is_zero() {
        let ms = request.within.as_millis();
        match ms % 1000 {
            0 => scope.push_str(&format!(" within {}s", ms / 1000)),
            _ => scope.push_str(&format!(" within {ms}ms")),
        }
    }
    scope
}

/// Up to three ids, newest first, with `...` when more matched.
fn ids(newest: &[Match], matched: u32) -> String {
    let mut ids: Vec<String> = newest
        .iter()
        .map(|found| found.summary.id.to_string())
        .collect();
    if matched as usize > ids.len() {
        ids.push("...".to_owned());
    }
    ids.join(", ")
}

/// Case-insensitive, with whitespace runs read as one space on both sides.
fn contains(haystack: &str, needle: &str) -> bool {
    let fold = |text: &str| {
        text.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    fold(haystack).contains(&fold(needle))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn since_takes_every_form_of_the_contract() {
        assert_eq!(SinceArg::parse("now").unwrap(), SinceArg::Now);
        assert_eq!(SinceArg::parse("0").unwrap(), SinceArg::Window(Since::All));
        assert_eq!(
            SinceArg::parse("2m").unwrap(),
            SinceArg::Ago(Duration::from_secs(120))
        );
        let id: Id = "01JDXK3M8Q2V7T5R9W4Y6Z0ABC".parse().unwrap();
        assert_eq!(
            SinceArg::parse("01jdxk3m8q2v7t5r9w4y6z0abc").unwrap(),
            SinceArg::Window(Since::After(id))
        );
        let at: Timestamp = "2026-11-29T12:00:00Z".parse().unwrap();
        assert_eq!(
            SinceArg::parse("2026-11-29T13:00:00+01:00").unwrap(),
            SinceArg::Window(Since::From(at))
        );
        assert!(SinceArg::parse("soon").is_err());
    }

    #[test]
    fn durations_and_zones_parse() {
        assert_eq!(duration("500ms", true), Some(Duration::from_millis(500)));
        assert_eq!(duration("15", true), Some(Duration::from_secs(15)));
        assert_eq!(duration("15", false), None);
        assert!(limited_duration("121s", "timeout").is_err());
        assert!(limited_duration("2m", "timeout").is_ok());
        assert!(time_zone(Some("Europe/Vienna")).is_ok());
        assert_eq!(
            time_zone(Some("+01:30")).unwrap(),
            TimeZone::fixed(Offset::from_seconds(5400).unwrap())
        );
        assert!(time_zone(Some("Mars/Olympus")).is_err());
    }

    #[test]
    fn contains_ignores_case_and_line_breaks() {
        assert!(contains(
            "Link expires\nin 30 Minutes.",
            "expires in 30 minutes"
        ));
        assert!(!contains("expires soon", "expires in"));
    }
}
