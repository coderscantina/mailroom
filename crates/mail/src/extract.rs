//! Link and one-time code extraction at ingest (mail model, "Extraction"). Reads the text
//! body, the HTML body, the subject and `List-Unsubscribe` of the outer message. The rules are exact, and
//! the fixture corpus holds the expected result of each one.

use mailroom_api::extract::{Code, Confidence, Link, LinkKind, LinkSource};
use memchr::memchr;

use crate::text::{DROPPED, Markup, attribute, skip_element};

/// What extraction found in one message.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Extracted {
    /// In order: HTML anchors, URLs in the text lines, `List-Unsubscribe` URLs.
    pub links: Vec<Link>,
    /// In order of first occurrence: text body, HTML body, subject.
    pub codes: Vec<Code>,
}

impl Extracted {
    /// The URL of the primary link.
    pub fn primary_link(&self) -> Option<&str> {
        self.links
            .iter()
            .find(|link| link.primary)
            .map(|link| link.url.as_str())
    }

    /// The value of the primary code.
    pub fn primary_code(&self) -> Option<&str> {
        self.codes
            .iter()
            .find(|code| code.primary)
            .map(|code| code.value.as_str())
    }
}

/// Extracts links and codes. `text` and `html` are the text lines of the bodies, `raw_html`
/// the HTML body as sent and `unsubscribe` the values of the `List-Unsubscribe` headers.
/// The subject is a source of codes only.
pub fn extract<'a>(
    subject: &str,
    text: &str,
    html: &str,
    raw_html: Option<&str>,
    unsubscribe: impl IntoIterator<Item = &'a str>,
) -> Extracted {
    Extracted {
        links: links(text, html, raw_html, unsubscribe),
        codes: codes(&[text, html, subject]),
    }
}

// Links

/// Keywords per kind, in the order the kinds are tried: anchor keywords, then URL keywords.
const KINDS: [(LinkKind, &[&str], &[&str]); 4] = [
    (
        LinkKind::Unsubscribe,
        &[
            "unsubscrib",
            "opt out",
            "opt-out",
            "abmeld",
            "abbestell",
            "austragen",
        ],
        &["unsub", "opt-out", "optout", "abmeld", "abbestell"],
    ),
    (
        LinkKind::Reset,
        &[
            "reset",
            "new password",
            "change password",
            "set password",
            "zurücksetz",
            "neues passwort",
            "passwort ändern",
            "kennwort ändern",
            "passwort festlegen",
        ],
        &["reset", "password", "passwort", "kennwort"],
    ),
    (
        LinkKind::Verify,
        &["verif", "confirm", "activat", "bestätig", "aktivier"],
        &["verif", "confirm", "activat", "bestaetig", "aktivier"],
    ),
    (
        LinkKind::Magic,
        &[
            "sign in",
            "sign-in",
            "signin",
            "log in",
            "log-in",
            "login",
            "magic link",
            "anmeld",
            "einlogg",
        ],
        &[
            "magic", "login", "log-in", "signin", "sign-in", "sign_in", "anmeld",
        ],
    ),
];

/// A link whose anchor text or path and query contain one of these signs up for a list, so
/// it is never `magic`: "Newsletter-Anmeldung" is a sign-up, not a sign-in.
const SIGN_UP: &[&str] = &["newsletter", "subscrib", "abonn"];

fn links<'a>(
    text: &str,
    html: &str,
    raw_html: Option<&str>,
    unsubscribe: impl IntoIterator<Item = &'a str>,
) -> Vec<Link> {
    let unsubscribe: Vec<&str> = unsubscribe.into_iter().flat_map(unsubscribe_urls).collect();
    let found = raw_html
        .map(anchors)
        .unwrap_or_default()
        .into_iter()
        .map(|(url, text)| (url, text, LinkSource::Html))
        .chain(
            [text, html]
                .into_iter()
                .flat_map(text_urls)
                .map(|(_, url)| (url.to_owned(), String::new(), LinkSource::Text)),
        )
        .chain(
            unsubscribe
                .iter()
                .map(|url| ((*url).to_owned(), String::new(), LinkSource::Header)),
        );

    let mut links: Vec<Link> = Vec::new();
    for (url, text, source) in found {
        if links.iter().any(|link| link.url == url) {
            continue;
        }
        let kind = kind(&url, &text, &unsubscribe);
        links.push(Link {
            url,
            text,
            source,
            kind,
            primary: false,
        });
    }
    if let Some(primary) = links.iter_mut().find(|link| link.kind.finishes_a_flow()) {
        primary.primary = true;
    }
    links
}

/// The kind of a link by the first rule that matches.
fn kind(url: &str, text: &str, unsubscribe: &[&str]) -> LinkKind {
    if unsubscribe.contains(&url) {
        return LinkKind::Unsubscribe;
    }
    let tokened = has_token(url);
    let text = text.to_lowercase();
    let path = path_and_query(url).to_lowercase();
    let sign_up = SIGN_UP
        .iter()
        .any(|word| text.contains(word) || path.contains(word));
    let tried = || {
        KINDS.iter().filter(move |(kind, ..)| {
            (tokened || !kind.finishes_a_flow()) && !(sign_up && *kind == LinkKind::Magic)
        })
    };
    if let Some((kind, ..)) =
        tried().find(|(_, words, _)| words.iter().any(|word| starts_a_word_in(&text, word)))
    {
        return *kind;
    }
    tried()
        .find(|(.., words)| words.iter().any(|word| path.contains(word)))
        .map_or(LinkKind::Other, |(kind, ..)| *kind)
}

/// Whether `keyword` occurs in `text` at the start of a word: at the start of the text or
/// after a character that is not a letter or digit.
fn starts_a_word_in(text: &str, keyword: &str) -> bool {
    text.match_indices(keyword).any(|(at, _)| {
        text[..at]
            .chars()
            .next_back()
            .is_none_or(|before| !before.is_alphanumeric())
    })
}

/// `path?query` without scheme, host and fragment.
fn path_and_query(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let rest = rest.split('#').next().unwrap_or_default();
    rest.find(['/', '?']).map_or("", |at| &rest[at..])
}

/// A non-empty query, or a path segment of at least 16 characters.
fn has_token(url: &str) -> bool {
    let target = path_and_query(url);
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    !query.is_empty() || path.split('/').any(|segment| segment.chars().count() >= 16)
}

/// The `http` and `https` URIs in angle brackets of a `List-Unsubscribe` value.
fn unsubscribe_urls(value: &str) -> impl Iterator<Item = &str> {
    value
        .split('<')
        .skip(1)
        .filter_map(|part| part.split_once('>').map(|(uri, _)| uri.trim()))
        .filter(|uri| is_web_url(uri))
}

/// Starts with `http://` or `https://`, in any case.
fn is_web_url(url: &str) -> bool {
    starts_with_ignoring_case(url, "http://") || starts_with_ignoring_case(url, "https://")
}

/// The `href` and anchor text of each `<a>` with an `http` or `https` URL, in document order.
fn anchors(html: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    // The open anchor: its URL (None when it is not a web URL), its text and the first alt.
    let mut open: Option<(Option<String>, String, Option<String>)> = None;
    let mut close = |open: &mut Option<(Option<String>, String, Option<String>)>| {
        if let Some((Some(url), text, alt)) = open.take() {
            let text = collapse(&text);
            let text = match text.is_empty() {
                true => alt.as_deref().map(collapse).unwrap_or_default(),
                false => text,
            };
            found.push((url, text));
        }
    };
    let mut rest = html;
    while let Some(at) = memchr(b'<', rest.as_bytes()) {
        if let Some((_, text, _)) = &mut open {
            text.push_str(&html_escape::decode_html_entities(&rest[..at]));
        }
        let tag = &rest[at..];
        let Some(markup) = Markup::read(tag) else {
            if let Some((_, text, _)) = &mut open {
                text.push('<');
            }
            rest = &tag[1..];
            continue;
        };
        let source = &tag[..markup.len];
        rest = &tag[markup.len..];
        let name = markup.name.to_ascii_lowercase();
        if markup.closing {
            if name == "a" {
                close(&mut open);
            }
        } else if DROPPED.contains(&name.as_str()) {
            rest = skip_element(rest, &name);
        } else if name == "a" {
            close(&mut open);
            let url = attribute(source, "href")
                .map(|href| {
                    html_escape::decode_html_entities(href)
                        .trim_matches(|c: char| c.is_ascii_whitespace())
                        .to_owned()
                })
                .filter(|url| is_web_url(url));
            open = Some((url, String::new(), None));
        } else if name == "img"
            && let Some((_, _, alt @ None)) = &mut open
        {
            *alt = Some(
                attribute(source, "alt")
                    .map(|alt| html_escape::decode_html_entities(alt).into_owned())
                    .unwrap_or_default(),
            );
        }
    }
    if let Some((_, text, _)) = &mut open {
        text.push_str(&html_escape::decode_html_entities(rest));
    }
    close(&mut open);
    found
}

/// Whitespace runs as one space, trimmed.
fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// URLs in text lines with their byte ranges: `https?://[^\s<>"\[\]]+`, case-insensitive,
/// then trailing punctuation removed.
fn text_urls(text: &str) -> impl Iterator<Item = (std::ops::Range<usize>, &str)> {
    let mut from = 0;
    std::iter::from_fn(move || {
        while let Some(found) = text.as_bytes()[from..]
            .iter()
            .position(|b| b.eq_ignore_ascii_case(&b'h'))
        {
            let start = from + found;
            from = start + 1;
            let rest = &text[start..];
            let scheme = if starts_with_ignoring_case(rest, "http://") {
                7
            } else if starts_with_ignoring_case(rest, "https://") {
                8
            } else {
                continue;
            };
            let len = rest[scheme..]
                .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '[' | ']'))
                .unwrap_or(rest.len() - scheme);
            from = start + scheme + len;
            let url = trim_url(&rest[..scheme + len]);
            // Nothing is left of a URL that was only its scheme and punctuation.
            if url.len() > scheme {
                return Some((start..start + url.len(), url));
            }
        }
        None
    })
}

fn starts_with_ignoring_case(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
}

/// Removes trailing `.,;:!?'`, and a trailing `)` while the URL has more `)` than `(`, until
/// nothing changes.
fn trim_url(mut url: &str) -> &str {
    loop {
        let before = url.len();
        url = url.trim_end_matches(['.', ',', ';', ':', '!', '?', '\'']);
        if url.ends_with(')') && url.matches(')').count() > url.matches('(').count() {
            url = &url[..url.len() - 1];
        }
        if url.len() == before {
            return url;
        }
    }
}

// Codes

/// A word that starts with one of these is never a context word, and a candidate with one
/// among the two words before it is dropped. English, German, French, Spanish, Italian.
const EXCLUDED: &[&str] = &[
    "order",
    "invoice",
    "receipt",
    "rechnung",
    "bestell",
    "auftrag",
    "kunden",
    "customer",
    "account",
    "konto",
    "ticket",
    "tracking",
    "sendung",
    "ref",
    "tel",
    "phone",
    "fax",
    "mobil",
    "voucher",
    "coupon",
    "promo",
    "gutschein",
    "rabatt",
    "discount",
    "iban",
    "postal",
    // French
    "commande",
    "factur",
    "reçu",
    "compte",
    "client",
    "tél",
    "suivi",
    "colis",
    "remise",
    "réduc",
    // Spanish
    "pedido",
    "recibo",
    "cuenta",
    "seguimiento",
    "envío",
    "envio",
    "cupón",
    "cupon",
    "descuento",
    // Italian
    "ordine",
    "fattur",
    "ricevut",
    "conto",
    "spedizion",
    "sconto",
    "buono",
];

/// Month names in full and as abbreviations, in English, German, French, Spanish and
/// Italian. A four-digit candidate after one is a year.
const MONTHS: &[&str] = &[
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
    "jan",
    "feb",
    "mar",
    "apr",
    "jun",
    "jul",
    "aug",
    "sep",
    "oct",
    "nov",
    "dec",
    "sept",
    // German
    "januar",
    "februar",
    "märz",
    "mai",
    "juni",
    "juli",
    "oktober",
    "dezember",
    "mär",
    "okt",
    "dez",
    // French
    "janvier",
    "février",
    "mars",
    "avril",
    "juin",
    "juillet",
    "août",
    "septembre",
    "octobre",
    "novembre",
    "décembre",
    "janv",
    "févr",
    "fév",
    "avr",
    "juil",
    "déc",
    // Spanish
    "enero",
    "febrero",
    "marzo",
    "abril",
    "mayo",
    "junio",
    "julio",
    "agosto",
    "septiembre",
    "setiembre",
    "octubre",
    "noviembre",
    "diciembre",
    "ene",
    "abr",
    "ago",
    "dic",
    // Italian
    "gennaio",
    "febbraio",
    "aprile",
    "maggio",
    "giugno",
    "luglio",
    "settembre",
    "ottobre",
    "dicembre",
    "gen",
    "mag",
    "giu",
    "lug",
    "set",
    "ott",
];

/// Endings of words that make a context word: `code` (also French) and `codes`, as in
/// passcode and Bestätigungscode. "Coder" and "encoded" do not end with one.
const CODE_ENDINGS: &[&str] = &["code", "codes"];

/// Parts of words that make a context word: Spanish `código`, Italian `codice`.
const CODE_PARTS: &[&str] = &["códig", "codig", "codic"];

/// A word in a source: its line, its range in characters within that line, and its
/// lowercase text.
struct Word {
    line: usize,
    start: usize,
    end: usize,
    lower: String,
}

impl Word {
    fn is_excluded(&self) -> bool {
        EXCLUDED
            .iter()
            .any(|keyword| self.lower.starts_with(keyword))
    }

    fn is_context(&self) -> bool {
        let lower = self.lower.as_str();
        !self.is_excluded()
            && (CODE_ENDINGS.iter().any(|ending| lower.ends_with(ending))
                || CODE_PARTS.iter().any(|part| lower.contains(part))
                || matches!(
                    lower,
                    "otp" | "otps" | "pin" | "tan" | "token" | "2fa" | "mfa"
                )
                || lower.starts_with("einmal"))
    }
}

/// A candidate before the drop rules: its line, range in characters and value.
struct Candidate {
    line: usize,
    start: usize,
    end: usize,
    value: String,
    numeric: bool,
    /// Lowercase letters and digits, kept only next to a context word.
    lowercase: bool,
}

fn codes(sources: &[&str]) -> Vec<Code> {
    let mut codes: Vec<Code> = Vec::new();
    for source in sources {
        for (value, confidence) in source_codes(source) {
            match codes.iter_mut().find(|code| code.value == value) {
                Some(code) => code.confidence = code.confidence.max(confidence),
                None => codes.push(Code {
                    value,
                    confidence,
                    primary: false,
                }),
            }
        }
    }
    let primary = codes
        .iter()
        .position(|code| code.confidence == Confidence::High)
        .or((!codes.is_empty()).then_some(0));
    if let Some(primary) = primary {
        codes[primary].primary = true;
    }
    codes
}

/// The codes of one source's text lines, in order, with duplicates.
fn source_codes(source: &str) -> Vec<(String, Confidence)> {
    // URLs never count: each becomes a space, which keeps the other positions.
    let lines: Vec<Vec<char>> = source
        .split('\n')
        .map(|line| {
            let mut line = line.to_owned();
            let urls: Vec<_> = text_urls(&line).map(|(range, _)| range).collect();
            for range in urls.into_iter().rev() {
                line.replace_range(range, " ");
            }
            line.chars().collect()
        })
        .collect();
    let words: Vec<Word> = lines
        .iter()
        .enumerate()
        .flat_map(|(line, chars)| line_words(line, chars))
        .collect();

    let mut found = Vec::new();
    for (index, chars) in lines.iter().enumerate() {
        let mut at = 0;
        while at < chars.len() {
            let Some(candidate) = candidate(chars, at, index) else {
                at += 1;
                continue;
            };
            at += 1;
            if dropped(chars, &candidate, &words) {
                continue;
            }
            if let Some(confidence) = confidence(&candidate, &lines, &words) {
                found.push((candidate.value, confidence));
                // A kept code is never also read from inside.
                at = candidate.end;
            }
        }
    }
    found
}

fn line_words(line: usize, chars: &[char]) -> Vec<Word> {
    let mut words = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        if !chars[at].is_alphanumeric() {
            at += 1;
            continue;
        }
        let start = at;
        while at < chars.len() && chars[at].is_alphanumeric() {
            at += 1;
        }
        words.push(Word {
            line,
            start,
            end: at,
            lower: chars[start..at].iter().collect::<String>().to_lowercase(),
        });
    }
    words
}

/// The longest code, in characters.
const MAX_CODE_CHARS: usize = 10;

/// The first alternative that matches at `at`: two groups of 3 or 4 digits joined by one
/// space or hyphen, 4 to 10 digits, or 4 to 10 of `A-Z0-9` or of `a-z0-9` with a letter and
/// a digit.
fn candidate(chars: &[char], at: usize, line: usize) -> Option<Candidate> {
    // No alternative reads past 10 characters, so a run is counted no further. Counting it
    // to its end made a 50 KB line of letters cost a second (milestone 05's stalled sender).
    let run = |from: usize, accept: fn(&char) -> bool| {
        chars[from.min(chars.len())..]
            .iter()
            .take(MAX_CODE_CHARS)
            .take_while(|c| accept(c))
            .count()
    };
    let digits = run(at, char::is_ascii_digit);
    let make = |end: usize, value: String, numeric: bool| Candidate {
        line,
        start: at,
        end,
        value,
        numeric,
        lowercase: false,
    };
    if (3..=4).contains(&digits) && matches!(chars.get(at + digits), Some(' ' | '-')) {
        let second = run(at + digits + 1, char::is_ascii_digit).min(4);
        if second >= 3 {
            let end = at + digits + 1 + second;
            let value = chars[at..end]
                .iter()
                .filter(|c| c.is_ascii_digit())
                .collect();
            return Some(make(end, value, true));
        }
    }
    if digits >= 4 {
        let end = at + digits;
        return Some(make(end, chars[at..end].iter().collect(), true));
    }
    type Accept = fn(&char) -> bool;
    let upper: Accept = |c| c.is_ascii_uppercase() || c.is_ascii_digit();
    let lower: Accept = |c| c.is_ascii_lowercase() || c.is_ascii_digit();
    for (accept, letter, lowercase) in [
        (upper, char::is_ascii_uppercase as Accept, false),
        (lower, char::is_ascii_lowercase, true),
    ] {
        let len = run(at, accept);
        let token = &chars[at..at + len];
        if len >= 4 && token.iter().any(letter) && token.iter().any(char::is_ascii_digit) {
            return Some(Candidate {
                lowercase,
                ..make(at + len, token.iter().collect(), false)
            });
        }
    }
    None
}

/// The drop rules: neighbouring characters, phone numbers, exclusion keywords and years.
/// A four-digit number is a year after a month name, `©` or `copyright`.
fn dropped(chars: &[char], candidate: &Candidate, words: &[Word]) -> bool {
    let (start, end) = (candidate.start, candidate.end);
    let before = start.checked_sub(1).map(|at| chars[at]);
    let before_that = start.checked_sub(2).map(|at| chars[at]);
    let after = chars.get(end).copied();
    let after_that = chars.get(end + 1).copied();
    let is_digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());

    if let Some(before) = before
        && (before.is_alphanumeric()
            || "-/_.+#@=&%$€£".contains(before)
            || (before == ':' && is_digit(before_that)))
    {
        return true;
    }
    if let Some(after) = after
        && (after.is_alphanumeric()
            || "-/_@%€".contains(after)
            || (".,:".contains(after) && is_digit(after_that)))
    {
        return true;
    }
    if candidate.numeric
        && ((before == Some(' ') && is_digit(before_that))
            || (after == Some(' ') && is_digit(after_that)))
    {
        return true;
    }
    let first = words
        .iter()
        .position(|word| word.line == candidate.line && word.start >= start)
        .unwrap_or(words.len());
    let previous = &words[first.saturating_sub(2)..first];
    let four_digits = candidate.value.len() == 4 && candidate.numeric;
    let after_copyright = chars[..start]
        .iter()
        .rev()
        .find(|c| !c.is_whitespace())
        .is_some_and(|c| *c == '©');
    if four_digits && after_copyright {
        return true;
    }
    previous.iter().any(|word| {
        word.is_excluded()
            || (four_digits && (word.lower == "copyright" || MONTHS.contains(&word.lower.as_str())))
    })
}

/// `high` with a context word close by on the line, or above a code that is the whole line.
/// `low` with a context word anywhere on the line or within two lines. `None` otherwise. A
/// lowercase candidate counts only with a context word close by on its line.
fn confidence(candidate: &Candidate, lines: &[Vec<char>], words: &[Word]) -> Option<Confidence> {
    let line = candidate.line;
    let own = |word: &Word| {
        word.line == line && word.start >= candidate.start && word.end <= candidate.end
    };
    let on_line: Vec<&Word> = words.iter().filter(|word| word.line == line).collect();
    let first = on_line.iter().position(|word| own(word));
    let last = on_line.iter().rposition(|word| own(word));
    let (Some(first), Some(last)) = (first, last) else {
        return None;
    };
    let near = on_line.iter().enumerate().any(|(index, word)| {
        word.is_context()
            && ((index < first && first - index - 1 <= 3)
                || (index > last && index - last - 1 <= 3))
    });
    if candidate.lowercase {
        return near.then_some(Confidence::High);
    }
    let chars = &lines[line];
    let whole_line = chars[..candidate.start].iter().all(|c| c.is_whitespace())
        && chars[candidate.end..].iter().all(|c| c.is_whitespace());
    let context_within = |above: usize, below: usize| {
        words.iter().any(|word| {
            word.is_context()
                && word.line != line
                && word.line + above >= line
                && word.line <= line + below
        })
    };
    if near || (whole_line && context_within(2, 0)) {
        return Some(Confidence::High);
    }
    let on_line_context = on_line.iter().any(|word| !own(word) && word.is_context());
    (on_line_context || context_within(2, 2)).then_some(Confidence::Low)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(text: &str) -> Vec<(String, Confidence)> {
        codes(&[text])
            .into_iter()
            .map(|code| (code.value, code.confidence))
            .collect()
    }

    #[test]
    fn text_urls_drop_trailing_punctuation() {
        let urls: Vec<&str> = text_urls(
            "(see https://x.test/a) and [x](https://x.test/b(c)). HTTPS://Y.test/?q=1, http://",
        )
        .map(|(_, url)| url)
        .collect();
        assert_eq!(
            urls,
            [
                "https://x.test/a",
                "https://x.test/b(c)",
                "HTTPS://Y.test/?q=1"
            ]
        );
    }

    #[test]
    fn anchors_take_text_or_the_first_alt_and_end_at_the_next_anchor() {
        let html = "<a href=' https://a.test/x?a=1&amp;b=2 '>Go <b>now</b></a>\
            <a href=\"mailto:x@y\">mail</a><a href=https://b.test/><img alt=\"Logo  here\"><img alt=no></a>\
            <A HREF=\"http://c.test\">unclosed <a href=\"https://d.test\">last";
        assert_eq!(
            anchors(html),
            [
                ("https://a.test/x?a=1&b=2".to_owned(), "Go now".to_owned()),
                ("https://b.test/".to_owned(), "Logo here".to_owned()),
                ("http://c.test".to_owned(), "unclosed".to_owned()),
                ("https://d.test".to_owned(), "last".to_owned()),
            ]
        );
    }

    #[test]
    fn kinds_need_a_token_except_unsubscribe() {
        assert_eq!(kind("https://x.test/login", "Log in", &[]), LinkKind::Other);
        assert_eq!(
            kind("https://x.test/login?t=1", "Open", &[]),
            LinkKind::Magic
        );
        assert_eq!(
            kind("https://x.test/u", "Unsubscribe", &[]),
            LinkKind::Unsubscribe
        );
        assert_eq!(
            kind("https://x.test/c?upn=1", "Reset your password", &[]),
            LinkKind::Reset
        );
        assert_eq!(
            kind("https://x.test/c?upn=1", "Preset", &[]),
            LinkKind::Other
        );
        assert_eq!(
            kind("https://x.test/a", "", &["https://x.test/a"]),
            LinkKind::Unsubscribe
        );
        assert_eq!(
            kind("https://x.test/subscribe?u=1", "Newsletter-Anmeldung", &[]),
            LinkKind::Other
        );
        assert_eq!(
            kind(
                "https://x.test/c?t=1",
                "Newsletter-Anmeldung bestätigen",
                &[]
            ),
            LinkKind::Verify
        );
    }

    #[test]
    fn codes_follow_context_and_drop_rules() {
        let high = Confidence::High;
        assert_eq!(values("Your code is 482 913."), [("482913".into(), high)]);
        assert_eq!(values("482913 is your code"), [("482913".into(), high)]);
        assert_eq!(values("Ihr Code lautet: K7F29Q"), [("K7F29Q".into(), high)]);
        assert_eq!(values("Your code\n739104"), [("739104".into(), high)]);
        assert_eq!(
            values("Enter 7391 now.\nThis code expires."),
            [("7391".into(), Confidence::Low)]
        );
        assert!(values("Code: 28.11.2026 and 2026-11-28 at 14:30").is_empty());
        assert!(values("Code: call +49 30 1234567").is_empty());
        assert!(values("promo code SAVE15NOW").is_empty());
        assert!(values("Gutscheincode: WINTER25").is_empty());
        assert!(values("Code valid until November 2026").is_empty());
        assert!(values("Your code is below.\n© 2026 Example").is_empty());
        assert!(values("Your code is below.\nCopyright 2026 Example").is_empty());
        assert!(values("© 2026 Coder's Cantina, 1020 Vienna").is_empty());
        assert_eq!(
            values("Dein Bestätigungscode: 4821"),
            [("4821".into(), high)]
        );
        assert!(values("Bestellnummer: 100423, code").is_empty());
        assert!(values("Your code is 482913 and no context here at all").len() == 1);
        assert!(values("482913").is_empty());
    }

    #[test]
    fn lowercase_codes_need_a_digit_and_a_context_word_close_by_also_in_the_subject() {
        let high = Confidence::High;
        assert_eq!(values("Your code is a7k2q9."), [("a7k2q9".into(), high)]);
        assert!(values("Your code is abcdef.").is_empty());
        assert!(values("Your code\na7k2q9").is_empty());
        assert!(values("This code is for your device id d4e5f6a1 only").is_empty());
        let codes = codes(&["", "", "Your sign-in code: k3m9p2"]);
        assert_eq!(codes[0].value, "k3m9p2");
        assert!(codes[0].primary);
    }

    #[test]
    fn duplicate_codes_keep_the_first_position_and_the_highest_confidence() {
        let codes = codes(&[
            "Use 1234 today.\nThat code and code 5678 work.",
            "Your code is 1234",
        ]);
        let summary: Vec<_> = codes
            .iter()
            .map(|code| (code.value.as_str(), code.confidence, code.primary))
            .collect();
        assert_eq!(
            summary,
            [
                ("1234", Confidence::High, true),
                ("5678", Confidence::High, false)
            ]
        );
    }
}
