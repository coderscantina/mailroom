//! The search language of the API contract: one parser for search, tag rules, wait, assert
//! and MCP. [`parse`] turns a query into a tree of terms. The store compiles that tree to
//! SQL, and [`When::resolve`] turns a date term into a moment once the zone and the current
//! time are known.

use jiff::civil::{Date, DateTime, Time};
use jiff::tz::{AmbiguousOffset, TimeZone};
use mailroom_api::{InboxName, Timestamp};

/// Limits from the API contract.
pub const MAX_QUERY_CHARS: usize = 1000;
pub const MAX_TERMS: usize = 50;
pub const MAX_DEPTH: usize = 8;

/// A parsed query. Without a root it matches every message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    pub root: Option<Expr>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expr {
    And(Vec<Expr>),
    Or(Vec<Expr>),
    Not(Box<Expr>),
    Term(Term),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Term {
    /// The tokens of `text`, adjacent and in order, in `field`. With `prefix` the last token
    /// matches as a prefix.
    Text {
        field: TextField,
        text: String,
        prefix: bool,
    },
    /// A header with this name, and with `value` one whose value starts with it.
    Header {
        name: String,
        value: Option<String>,
    },
    Inbox(InboxName),
    /// The tag, lowercased.
    Tag(String),
    /// The `Message-ID` without angle brackets.
    MessageId(String),
    Read(bool),
    Has(Has),
    /// Received at or after.
    After(When),
    /// Received before.
    Before(When),
    /// Raw size above this many bytes.
    Larger(u64),
    /// Raw size below this many bytes.
    Smaller(u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextField {
    /// Subject, addresses, text and HTML text. Not the headers.
    Any,
    From,
    /// Any recipient: To, Cc, Bcc or envelope-only.
    To,
    Cc,
    Bcc,
    Subject,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Has {
    Attachment,
    Link,
    Code,
    Html,
}

/// The value of `after:` and `before:`, as written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    /// Midnight at the start of the day in the request's zone.
    Date(Date),
    /// That moment in the request's zone.
    DateTime(DateTime),
    /// A time with an offset. The request's zone is ignored.
    Instant(Timestamp),
    /// Today in the request's zone at this time.
    Time(Time),
    /// Now minus this many seconds.
    Ago(i64),
    Today,
    Yesterday,
}

/// Why a query does not parse. Offsets count Unicode code points from 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryError {
    /// What is wrong and how to fix it.
    pub message: String,
    pub position: u32,
    /// The length of the bad token, 0 at the end of the input.
    pub length: u32,
    /// A short phrase such as `a value`.
    pub expected: String,
}

impl std::fmt::Display for QueryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for QueryError {}

/// Parses a query. An empty one matches every message.
pub fn parse(query: &str) -> Result<Query, QueryError> {
    let mut parser = Parser {
        chars: query.chars().collect(),
        pos: 0,
        terms: 0,
        depth: 0,
    };
    if parser.chars.len() > MAX_QUERY_CHARS {
        let over = parser.chars.len() - MAX_QUERY_CHARS;
        return Err(error(
            MAX_QUERY_CHARS,
            over,
            "The query is longer than 1,000 characters. Shorten it.",
            "at most 1,000 characters",
        ));
    }
    let items = parser.and_items()?;
    if parser.peek() == Some(')') {
        return Err(error(
            parser.pos,
            1,
            "Unexpected `)`. Remove it or add the opening `(`.",
            "a term or the end of the query",
        ));
    }
    Ok(Query {
        root: (!items.is_empty()).then(|| group(items, Expr::And)),
    })
}

impl When {
    /// The moment this value names. `tz` is the request's zone and `now` the current time. A
    /// local time in a DST gap moves forward to the first valid moment, and one that occurs
    /// twice takes the earlier.
    pub fn resolve(&self, tz: &TimeZone, now: Timestamp) -> Timestamp {
        let today = || tz.to_datetime(now.as_jiff()).date();
        let midnight = |date: Date| date.at(0, 0, 0, 0);
        match *self {
            Self::Instant(at) => at,
            Self::Ago(seconds) => {
                Timestamp::from_millis(now.as_millis().saturating_sub(seconds.saturating_mul(1000)))
            }
            Self::Date(date) => local(tz, midnight(date)),
            Self::DateTime(datetime) => local(tz, datetime),
            Self::Time(time) => local(tz, today().to_datetime(time)),
            Self::Today => local(tz, midnight(today())),
            Self::Yesterday => {
                let today = today();
                local(tz, midnight(today.yesterday().unwrap_or(today)))
            }
        }
    }

    fn parse(value: &str) -> Option<Self> {
        let lower = value.to_ascii_lowercase();
        match lower.as_str() {
            "today" => return Some(Self::Today),
            "yesterday" => return Some(Self::Yesterday),
            _ => {}
        }
        if let Some(seconds) = number_with_unit(&lower, &DURATION_UNITS) {
            return i64::try_from(seconds).ok().map(Self::Ago);
        }
        let bytes = lower.as_bytes();
        let is_date = bytes.len() >= 10 && bytes[4] == b'-' && bytes[7] == b'-';
        if !is_date {
            let is_time = matches!(bytes.len(), 5 | 8) && bytes[2] == b':';
            return is_time
                .then(|| value.parse().ok().map(Self::Time))
                .flatten();
        }
        if bytes.len() == 10 {
            return value.parse().ok().map(Self::Date);
        }
        let time = &lower[10..];
        if time.ends_with('z') || time.contains(['+', '-']) {
            let instant: jiff::Timestamp = value.parse().ok()?;
            return Some(Self::Instant(instant.into()));
        }
        value.parse().ok().map(Self::DateTime)
    }
}

/// A local date and time as a moment in `tz`.
fn local(tz: &TimeZone, datetime: DateTime) -> Timestamp {
    let ambiguous = tz.to_ambiguous_timestamp(datetime);
    let is_gap = matches!(ambiguous.offset(), AmbiguousOffset::Gap { .. });
    // Out of jiff's range only for years near -9999 and 9999.
    let Ok(earlier) = ambiguous.earlier() else {
        return Timestamp::from_millis(0);
    };
    if is_gap {
        // `earlier` lies before the gap. The transition after it is the first valid moment.
        if let Some(transition) = tz.following(earlier).next() {
            return transition.timestamp().into();
        }
    }
    earlier.into()
}

const DURATION_UNITS: [(&str, u64); 5] = [
    ("s", 1),
    ("m", 60),
    ("h", 3600),
    ("d", 86_400),
    ("w", 604_800),
];

const SIZE_UNITS: [(&str, u64); 6] = [
    ("", 1),
    ("b", 1),
    ("k", 1 << 10),
    ("kb", 1 << 10),
    ("m", 1 << 20),
    ("mb", 1 << 20),
];

/// A whole number followed by one of `units`, as the product. `value` is lowercase.
fn number_with_unit(value: &str, units: &[(&str, u64)]) -> Option<u64> {
    let digits = value.bytes().take_while(u8::is_ascii_digit).count();
    let (number, unit) = value.split_at(digits);
    let (_, factor) = units.iter().find(|(name, _)| *name == unit)?;
    number.parse::<u64>().ok()?.checked_mul(*factor)
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
    terms: usize,
    depth: usize,
}

/// A field value with its place in the query.
struct Value {
    text: String,
    start: usize,
    len: usize,
    quoted: bool,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn skip_whitespace(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.pos += 1;
        }
    }

    /// The length of the operator at the cursor: `OR` or `AND` in uppercase as a whole word.
    fn operator(&self, word: &str) -> Option<usize> {
        let len = word.len();
        let rest = self.chars.get(self.pos..)?;
        let is_word = rest.len() >= len
            && rest[..len].iter().copied().eq(word.chars())
            && !rest.get(len).copied().is_some_and(is_word_char);
        is_word.then_some(len)
    }

    /// `and_expr`: terms up to a `)` or the end, joined by whitespace or `AND`.
    fn and_items(&mut self) -> Result<Vec<Expr>, QueryError> {
        let mut items = Vec::new();
        loop {
            self.skip_whitespace();
            if matches!(self.peek(), None | Some(')')) {
                return Ok(items);
            }
            if let Some(len) = self.operator("AND") {
                if items.is_empty() {
                    return Err(self.missing_term("before", "AND", len));
                }
                self.pos += len;
                self.expect_term_after("AND")?;
                continue;
            }
            if let Some(len) = self.operator("OR") {
                return Err(self.missing_term("before", "OR", len));
            }
            items.push(self.or_expr()?);
        }
    }

    fn or_expr(&mut self) -> Result<Expr, QueryError> {
        let mut items = vec![self.unary()?];
        loop {
            let before = self.pos;
            self.skip_whitespace();
            let Some(len) = self.operator("OR") else {
                self.pos = before;
                return Ok(group(items, Expr::Or));
            };
            self.pos += len;
            self.expect_term_after("OR")?;
            items.push(self.unary()?);
        }
    }

    /// Skips whitespace after an operator and fails unless a term starts there.
    fn expect_term_after(&mut self, operator: &str) -> Result<(), QueryError> {
        self.skip_whitespace();
        let bad = match self.peek() {
            None => Some(0),
            Some(')') => Some(1),
            Some(_) => self.operator("OR").or_else(|| self.operator("AND")),
        };
        match bad {
            Some(len) => Err(self.missing_term("after", operator, len)),
            None => Ok(()),
        }
    }

    fn missing_term(&self, side: &str, operator: &str, len: usize) -> QueryError {
        error(
            self.pos,
            len,
            format!(
                "Expected a term {side} `{operator}`. Add one, or write `{}` in lowercase to search for the word.",
                operator.to_lowercase()
            ),
            format!("a term {side} `{operator}`"),
        )
    }

    fn unary(&mut self) -> Result<Expr, QueryError> {
        if self.peek() != Some('-') {
            return self.atom();
        }
        self.pos += 1;
        if self.peek().is_none_or(|c| c.is_whitespace() || c == ')') {
            return Err(error(
                self.pos,
                0,
                "Expected a term after `-`. Write the term right after it, as in `-tag:spam`.",
                "a term after `-`",
            ));
        }
        Ok(Expr::Not(Box::new(self.atom()?)))
    }

    fn atom(&mut self) -> Result<Expr, QueryError> {
        let start = self.pos;
        if self.peek() == Some('(') {
            return self.parenthesized();
        }
        let term = if self.peek() == Some('"') {
            Term::Text {
                field: TextField::Any,
                text: self.phrase()?,
                prefix: false,
            }
        } else {
            self.word()?
        };
        self.terms += 1;
        if self.terms > MAX_TERMS {
            return Err(error(
                start,
                self.pos - start,
                "The query has more than 50 terms. Remove some.",
                "at most 50 terms",
            ));
        }
        Ok(Expr::Term(term))
    }

    fn parenthesized(&mut self) -> Result<Expr, QueryError> {
        let open = self.pos;
        if self.depth == MAX_DEPTH {
            return Err(error(
                open,
                1,
                "Parentheses are nested more than 8 levels deep. Flatten the query.",
                "at most 8 levels of parentheses",
            ));
        }
        self.pos += 1;
        self.depth += 1;
        let items = self.and_items()?;
        self.depth -= 1;
        if self.peek() != Some(')') {
            return Err(error(
                open,
                1,
                "Unclosed parenthesis. Add the closing `)`.",
                "a closing `)`",
            ));
        }
        if items.is_empty() {
            return Err(error(
                self.pos,
                1,
                "Empty parentheses. Put a term inside or remove them.",
                "a term",
            ));
        }
        self.pos += 1;
        Ok(group(items, Expr::And))
    }

    /// A quoted phrase at the cursor, with `\"` and `\\` unescaped.
    fn phrase(&mut self) -> Result<String, QueryError> {
        let open = self.pos;
        let mut text = String::new();
        self.pos += 1;
        loop {
            match self.peek() {
                None => {
                    return Err(error(
                        open,
                        self.chars.len() - open,
                        "Unclosed quote. Add the closing `\"`.",
                        "a closing `\"`",
                    ));
                }
                Some('"') => {
                    self.pos += 1;
                    return Ok(text);
                }
                Some('\\') if matches!(self.chars.get(self.pos + 1), Some('"' | '\\')) => {
                    text.push(self.chars[self.pos + 1]);
                    self.pos += 2;
                }
                Some(c) => {
                    text.push(c);
                    self.pos += 1;
                }
            }
        }
    }

    /// A free word or a `field:value` term at the cursor.
    fn word(&mut self) -> Result<Term, QueryError> {
        let start = self.pos;
        while self.peek().is_some_and(is_word_char) {
            self.pos += 1;
        }
        let word = &self.chars[start..self.pos];
        let Some(colon) = word.iter().position(|&c| c == ':') else {
            let (text, prefix) = split_prefix(word.iter().collect());
            return Ok(Term::Text {
                field: TextField::Any,
                text,
                prefix,
            });
        };
        let name: String = word[..colon].iter().collect::<String>().to_lowercase();
        let Some(field) = Field::named(&name) else {
            return Err(error(
                start,
                colon,
                format!(
                    "Unknown field `{name}`. Use one of {}, or put the text in quotes.",
                    Field::NAMES.join(", ")
                ),
                "a field name",
            ));
        };
        let value_start = start + colon + 1;
        let unquoted: String = word[colon + 1..].iter().collect();
        let value = if !unquoted.is_empty() {
            Value {
                len: self.pos - value_start,
                text: unquoted,
                start: value_start,
                quoted: false,
            }
        } else if self.peek() == Some('"') {
            Value {
                text: self.phrase()?,
                start: value_start,
                len: self.pos - value_start,
                quoted: true,
            }
        } else {
            return Err(error(
                value_start,
                0,
                format!(
                    "Expected a value after `{name}:`, as in `{name}:{}`.",
                    field.example()
                ),
                "a value",
            ));
        };
        field.term(&name, value)
    }
}

#[derive(Debug, Clone, Copy)]
enum Field {
    Text(TextField),
    Inbox,
    Tag,
    MessageId,
    Header,
    Is,
    Has,
    After,
    Before,
    Larger,
    Smaller,
}

impl Field {
    const NAMES: [&str; 15] = [
        "from",
        "to",
        "cc",
        "bcc",
        "subject",
        "inbox",
        "tag",
        "message-id",
        "header",
        "is",
        "has",
        "after",
        "before",
        "larger",
        "smaller",
    ];

    fn named(name: &str) -> Option<Self> {
        Some(match name {
            "from" => Self::Text(TextField::From),
            "to" => Self::Text(TextField::To),
            "cc" => Self::Text(TextField::Cc),
            "bcc" => Self::Text(TextField::Bcc),
            "subject" => Self::Text(TextField::Subject),
            "inbox" => Self::Inbox,
            "tag" => Self::Tag,
            "message-id" => Self::MessageId,
            "header" => Self::Header,
            "is" => Self::Is,
            "has" => Self::Has,
            "after" => Self::After,
            "before" => Self::Before,
            "larger" => Self::Larger,
            "smaller" => Self::Smaller,
            _ => return None,
        })
    }

    fn example(self) -> &'static str {
        match self {
            Self::Text(TextField::Subject) => "reset",
            Self::Text(_) => "alice@shop.test",
            Self::Inbox => "shop",
            Self::Tag => "checkout",
            Self::MessageId => "abc@shop.test",
            Self::Header => "X-Mailer=Laravel",
            Self::Is => "unread",
            Self::Has => "attachment",
            Self::After | Self::Before => "2026-11-28",
            Self::Larger | Self::Smaller => "500k",
        }
    }

    fn term(self, name: &str, value: Value) -> Result<Term, QueryError> {
        let invalid =
            |message: String, expected: &str| Err(error(value.start, value.len, message, expected));
        if let Self::Text(field) = self {
            let (text, prefix) = if value.quoted {
                (value.text, false)
            } else {
                split_prefix(value.text)
            };
            return Ok(Term::Text {
                field,
                text,
                prefix,
            });
        }
        let lower = value.text.trim().to_lowercase();
        match self {
            Self::Is => match lower.as_str() {
                "read" => Ok(Term::Read(true)),
                "unread" => Ok(Term::Read(false)),
                _ => invalid(
                    format!("`is:` takes `read` or `unread`, not `{}`.", value.text),
                    "`read` or `unread`",
                ),
            },
            Self::Has => match lower.as_str() {
                "attachment" => Ok(Term::Has(Has::Attachment)),
                "link" => Ok(Term::Has(Has::Link)),
                "code" => Ok(Term::Has(Has::Code)),
                "html" => Ok(Term::Has(Has::Html)),
                _ => invalid(
                    format!(
                        "`has:` takes `attachment`, `link`, `code` or `html`, not `{}`.",
                        value.text
                    ),
                    "`attachment`, `link`, `code` or `html`",
                ),
            },
            Self::After | Self::Before => match When::parse(value.text.trim()) {
                Some(when) if matches!(self, Self::After) => Ok(Term::After(when)),
                Some(when) => Ok(Term::Before(when)),
                None => invalid(
                    format!(
                        "`{}` is not a date, time, duration or keyword. Use a form like `2026-11-28`, `2026-11-28T14:30`, `14:30`, `10m` or `today`.",
                        value.text
                    ),
                    "a date like 2026-11-28, a time, a duration or a keyword",
                ),
            },
            Self::Larger | Self::Smaller => match number_with_unit(&lower, &SIZE_UNITS) {
                Some(bytes) if matches!(self, Self::Larger) => Ok(Term::Larger(bytes)),
                Some(bytes) => Ok(Term::Smaller(bytes)),
                None => invalid(
                    format!(
                        "`{}` is not a size. Use a form like `500k` or `2mb`.",
                        value.text
                    ),
                    "a size like `500k`",
                ),
            },
            Self::Inbox | Self::Tag | Self::MessageId | Self::Header => {
                if !value.quoted && value.text.ends_with('*') {
                    return Err(error(
                        value.start + value.len - 1,
                        1,
                        format!(
                            "No prefix match on `{name}`. Remove the `*`: it works on free words, from, to, cc, bcc and subject."
                        ),
                        "no `*`",
                    ));
                }
                match self {
                    Self::Inbox => match InboxName::normalize(&value.text) {
                        Some(inbox) => Ok(Term::Inbox(inbox)),
                        None => invalid(
                            format!("`{}` is not an inbox name.", value.text),
                            "an inbox name",
                        ),
                    },
                    Self::Tag => Ok(Term::Tag(lower)),
                    Self::MessageId => {
                        let id = value.text.trim();
                        let id = id.strip_prefix('<').unwrap_or(id);
                        Ok(Term::MessageId(
                            id.strip_suffix('>').unwrap_or(id).to_owned(),
                        ))
                    }
                    _ => {
                        let (header, header_value) = match value.text.split_once('=') {
                            Some((header, value)) => (header, Some(value.to_owned())),
                            None => (value.text.as_str(), None),
                        };
                        if header.trim().is_empty() {
                            return invalid(
                                "`header:` needs a header name, as in `header:X-Mailer` or `header:X-Mailer=Laravel`.".to_owned(),
                                "a header name",
                            );
                        }
                        Ok(Term::Header {
                            name: header.trim().to_owned(),
                            value: header_value,
                        })
                    }
                }
            }
            Self::Text(_) => unreachable!("text fields return above"),
        }
    }
}

/// Any character except whitespace, parentheses and the double quote.
fn is_word_char(c: char) -> bool {
    !c.is_whitespace() && !matches!(c, '(' | ')' | '"')
}

/// Splits a trailing `*` off a word. A lone `*` stays a word.
fn split_prefix(word: String) -> (String, bool) {
    match word.strip_suffix('*') {
        Some(stem) if !stem.is_empty() => (stem.to_owned(), true),
        _ => (word, false),
    }
}

/// One item as itself, several under `wrap`.
fn group(mut items: Vec<Expr>, wrap: fn(Vec<Expr>) -> Expr) -> Expr {
    if items.len() == 1 {
        items.remove(0)
    } else {
        wrap(items)
    }
}

fn error(
    position: usize,
    length: usize,
    message: impl Into<String>,
    expected: impl Into<String>,
) -> QueryError {
    QueryError {
        message: message.into(),
        position: position as u32,
        length: length as u32,
        expected: expected.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(field: TextField, text: &str) -> Expr {
        Expr::Term(Term::Text {
            field,
            text: text.to_owned(),
            prefix: false,
        })
    }

    fn word(word: &str) -> Expr {
        text(TextField::Any, word)
    }

    fn root(query: &str) -> Expr {
        parse(query).unwrap().root.unwrap()
    }

    fn not(expr: Expr) -> Expr {
        Expr::Not(Box::new(expr))
    }

    fn fails(query: &str) -> (u32, u32) {
        let error = parse(query).unwrap_err();
        assert!(!error.message.is_empty() && !error.expected.is_empty());
        (error.position, error.length)
    }

    fn at(when: When, tz: &str) -> String {
        let now: Timestamp = "2026-11-29T12:00:00Z".parse().unwrap();
        let tz = TimeZone::get(tz).unwrap();
        when.resolve(&tz, now).to_string()
    }

    fn after(query: &str) -> When {
        match root(query) {
            Expr::Term(Term::After(when) | Term::Before(when)) => when,
            other => panic!("not a date term: {other:?}"),
        }
    }

    /// Rows 1 to 32 of the contract's test table.
    #[test]
    fn valid_rows_of_the_test_table_parse() {
        assert_eq!(root("reset"), word("reset"));
        assert_eq!(
            root("Reset PASSWORD"),
            Expr::And(vec![word("Reset"), word("PASSWORD")])
        );
        assert_eq!(root("\"reset your password\""), word("reset your password"));
        assert_eq!(
            root("pass*"),
            Expr::Term(Term::Text {
                field: TextField::Any,
                text: "pass".to_owned(),
                prefix: true
            })
        );
        assert_eq!(root("e-mail"), word("e-mail"));
        assert_eq!(
            root("a or b"),
            Expr::And(vec![word("a"), word("or"), word("b")])
        );
        assert_eq!(
            root("from:alice@shop.test"),
            text(TextField::From, "alice@shop.test")
        );
        assert_eq!(root("from:shop.test"), text(TextField::From, "shop.test"));
        assert_eq!(root("FROM:Alice"), text(TextField::From, "Alice"));
        assert_eq!(root("to:bob"), text(TextField::To, "bob"));
        assert_eq!(
            root("bcc:audit@shop.test"),
            text(TextField::Bcc, "audit@shop.test")
        );
        assert_eq!(
            root("subject:\"order confirmed\""),
            text(TextField::Subject, "order confirmed")
        );
        assert_eq!(
            root("inbox:Shop"),
            Expr::Term(Term::Inbox(InboxName::normalize("shop").unwrap()))
        );
        assert_eq!(
            root("tag:checkout"),
            Expr::Term(Term::Tag("checkout".to_owned()))
        );
        for query in ["message-id:<abc@shop.test>", "message-id:abc@shop.test"] {
            assert_eq!(
                root(query),
                Expr::Term(Term::MessageId("abc@shop.test".to_owned()))
            );
        }
        assert_eq!(
            root("header:X-Mailer=Laravel"),
            Expr::Term(Term::Header {
                name: "X-Mailer".to_owned(),
                value: Some("Laravel".to_owned())
            })
        );
        assert_eq!(
            root("header:List-Unsubscribe"),
            Expr::Term(Term::Header {
                name: "List-Unsubscribe".to_owned(),
                value: None
            })
        );
        assert_eq!(
            root("is:unread has:attachment"),
            Expr::And(vec![
                Expr::Term(Term::Read(false)),
                Expr::Term(Term::Has(Has::Attachment))
            ])
        );
        assert_eq!(
            root("has:code -has:link"),
            Expr::And(vec![
                Expr::Term(Term::Has(Has::Code)),
                not(Expr::Term(Term::Has(Has::Link)))
            ])
        );
        assert_eq!(root("larger:500k"), Expr::Term(Term::Larger(512_000)));
        assert_eq!(root("smaller:2MB"), Expr::Term(Term::Smaller(2_097_152)));
        assert_eq!(
            root("from:shop subject:reset OR subject:verify"),
            Expr::And(vec![
                text(TextField::From, "shop"),
                Expr::Or(vec![
                    text(TextField::Subject, "reset"),
                    text(TextField::Subject, "verify")
                ])
            ])
        );
        assert_eq!(
            root("(from:a OR from:b) -tag:spam"),
            Expr::And(vec![
                Expr::Or(vec![text(TextField::From, "a"), text(TextField::From, "b")]),
                not(Expr::Term(Term::Tag("spam".to_owned())))
            ])
        );
        assert_eq!(root("-\"newsletter\""), not(word("newsletter")));
        assert_eq!(root(r#""say \"hi\" now""#), word("say \"hi\" now"));
        assert_eq!(parse("").unwrap().root, None);
        assert_eq!(parse("  \t ").unwrap().root, None);
    }

    /// Rows 20 to 25: dates, times, durations and keywords.
    #[test]
    fn dates_resolve_in_the_request_zone() {
        assert_eq!(at(after("after:10m"), "UTC"), "2026-11-29T11:50:00.000Z");
        assert_eq!(
            at(after("before:2026-11-29"), "Europe/Vienna"),
            "2026-11-28T23:00:00.000Z"
        );
        assert_eq!(
            at(after("after:2026-11-28"), "UTC"),
            "2026-11-28T00:00:00.000Z"
        );
        assert_eq!(
            at(after("before:2026-11-29"), "UTC"),
            "2026-11-29T00:00:00.000Z"
        );
        assert_eq!(
            at(after("after:14:30"), "Europe/Vienna"),
            "2026-11-29T13:30:00.000Z"
        );
        assert_eq!(
            at(after("after:2026-11-29T08:00Z"), "Europe/Vienna"),
            "2026-11-29T08:00:00.000Z"
        );
        assert_eq!(
            at(after("after:yesterday"), "UTC"),
            "2026-11-28T00:00:00.000Z"
        );
        // The other forms of the dates table.
        assert_eq!(
            at(after("after:2026-11-28T14:30:15"), "Europe/Vienna"),
            "2026-11-28T13:30:15.000Z"
        );
        assert_eq!(
            at(after("after:2026-11-28T14:30+01:00"), "UTC"),
            "2026-11-28T13:30:00.000Z"
        );
        assert_eq!(
            at(after("after:14:30:15"), "UTC"),
            "2026-11-29T14:30:15.000Z"
        );
        assert_eq!(
            at(after("after:TODAY"), "Europe/Vienna"),
            "2026-11-28T23:00:00.000Z"
        );
        assert_eq!(at(after("after:1W"), "UTC"), "2026-11-22T12:00:00.000Z");
    }

    #[test]
    fn local_times_in_a_dst_change_follow_the_contract() {
        // 02:30 does not exist on 2026-03-29 in Vienna: forward to 03:00 CEST.
        assert_eq!(
            at(after("after:2026-03-29T02:30"), "Europe/Vienna"),
            "2026-03-29T01:00:00.000Z"
        );
        // 02:30 occurs twice on 2026-10-25: the earlier one, still CEST.
        assert_eq!(
            at(after("after:2026-10-25T02:30"), "Europe/Vienna"),
            "2026-10-25T00:30:00.000Z"
        );
    }

    /// Rows 33 to 45: position and length of each error.
    #[test]
    fn invalid_rows_of_the_test_table_fail_at_their_position() {
        assert_eq!(fails("subject:\"unclosed"), (8, 9));
        assert_eq!(fails("form:alice"), (0, 4));
        assert_eq!(fails("https://shop.test"), (0, 5));
        assert_eq!(fails("is:starred"), (3, 7));
        assert_eq!(fails("after:soon"), (6, 4));
        assert_eq!(fails("larger:5x"), (7, 2));
        assert_eq!(fails("tag:check*"), (9, 1));
        assert_eq!(fails("from:"), (5, 0));
        assert_eq!(fails("a OR"), (4, 0));
        assert_eq!(fails("OR a"), (0, 2));
        assert_eq!(fails("(a b"), (0, 1));
        assert_eq!(fails("a)"), (1, 1));
        assert_eq!(fails("-"), (1, 0));
    }

    #[test]
    fn positions_count_code_points() {
        assert_eq!(fails("für form:x"), (4, 4));
    }

    #[test]
    fn limits_hold() {
        let terms = vec!["a"; MAX_TERMS].join(" ");
        assert!(parse(&terms).is_ok());
        assert_eq!(fails(&format!("{terms} b")), (100, 1));
        let nested = format!("{}a{}", "(".repeat(MAX_DEPTH), ")".repeat(MAX_DEPTH));
        assert!(parse(&nested).is_ok());
        assert_eq!(fails(&format!("({nested})")), (MAX_DEPTH as u32, 1));
        assert_eq!(fails(&"a".repeat(MAX_QUERY_CHARS + 3)), (1000, 3));
    }

    #[test]
    fn operators_need_terms_on_both_sides() {
        assert_eq!(fails("a OR OR b"), (5, 2));
        assert_eq!(fails("a AND"), (5, 0));
        assert_eq!(fails("AND a"), (0, 3));
        assert_eq!(fails("(a OR )"), (6, 1));
        assert_eq!(fails("()"), (1, 1));
        assert_eq!(root("a AND b"), Expr::And(vec![word("a"), word("b")]));
        assert_eq!(root("ORDER"), word("ORDER"));
    }
}
