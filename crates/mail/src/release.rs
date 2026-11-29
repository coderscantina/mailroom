//! What a release changes about a message before it goes to the relay (mail model,
//! "Release"): nothing but an optional `From` and an optional `Subject` prefix, and the
//! recipient allowlist it has to pass first.

use base64::Engine as _;

/// What a release changes. `None` keeps the header as it is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rewrite<'a> {
    /// The new `From` value, already formatted for a header, such as `QA <qa@example.test>`.
    pub from: Option<&'a str>,
    /// Put in front of the subject, followed by a space. Encoded when it is not ASCII.
    pub subject_prefix: Option<&'a str>,
}

/// The raw message with the rewrite applied. Every byte outside the changed header lines is
/// kept, so a release without a rewrite sends the stored message unchanged. A missing `From`
/// or `Subject` is added at the end of the header block.
pub fn rewrite(raw: &[u8], rewrite: Rewrite<'_>) -> Vec<u8> {
    if rewrite.from.is_none() && rewrite.subject_prefix.is_none() {
        return raw.to_vec();
    }
    let header_end = header_end(raw);
    let eol: &[u8] = if raw[..header_end].contains(&b'\r') {
        b"\r\n"
    } else {
        b"\n"
    };
    let fields = fields(&raw[..header_end]);
    let find = |name: &str| fields.iter().find(|field| field.is(raw, name));

    // Each change replaces one span of the header block, or adds a line at its end.
    let mut changes: Vec<(usize, usize, Vec<u8>)> = Vec::new();
    if let Some(from) = rewrite.from {
        let line = [b"From: ", from.as_bytes(), eol].concat();
        match find("from") {
            Some(field) => changes.push((field.start, field.end, line)),
            None => changes.push((header_end, header_end, line)),
        }
    }
    if let Some(prefix) = rewrite.subject_prefix {
        let prefix = encode_word(prefix.trim());
        match find("subject") {
            Some(field) => {
                // After the colon and the space that follows it.
                let colon = field.start + field.name_len + 1;
                let value = colon
                    + raw[colon..field.end]
                        .iter()
                        .take_while(|byte| matches!(byte, b' ' | b'\t'))
                        .count();
                changes.push((value, value, [prefix.as_bytes(), b" "].concat()));
            }
            None => changes.push((
                header_end,
                header_end,
                [b"Subject: ", prefix.as_bytes(), eol].concat(),
            )),
        }
    }
    changes.sort_by_key(|change| change.0);

    let mut out = Vec::with_capacity(raw.len() + 128);
    let mut at = 0;
    for (start, end, bytes) in changes {
        out.extend_from_slice(&raw[at..start]);
        out.extend_from_slice(&bytes);
        at = end;
    }
    out.extend_from_slice(&raw[at..]);
    out
}

/// Whether `address` passes the allowlist: it matches one of the patterns, where `*` stands
/// for any run of characters and case does not count. An empty allowlist blocks every
/// release (Mike, 2026-11-29); `*` lets every recipient through.
pub fn allowed(patterns: &[String], address: &str) -> bool {
    patterns.iter().any(|pattern| glob(pattern, address))
}

/// `pattern` with `*` wildcards matches all of `text`, ignoring ASCII case.
fn glob(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.trim().to_lowercase().chars().collect();
    let text: Vec<char> = text.trim().to_lowercase().chars().collect();
    let (mut p, mut t) = (0, 0);
    // The last `*` seen and the text position it was tried at.
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        if p < pattern.len() && pattern[p] == '*' {
            star = Some((p, t));
            p += 1;
        } else if p < pattern.len() && pattern[p] == text[t] {
            p += 1;
            t += 1;
        } else if let Some((star_p, star_t)) = star {
            // Let the star take one more character and try again.
            p = star_p + 1;
            t = star_t + 1;
            star = Some((star_p, star_t + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}

/// Where the header block ends: after the line break that ends the last header, before the
/// blank line. The whole message when there is no blank line.
fn header_end(raw: &[u8]) -> usize {
    let mut at = 0;
    while at < raw.len() {
        let rest = &raw[at..];
        if rest.starts_with(b"\r\n") || rest.starts_with(b"\n") {
            return at;
        }
        match memchr::memchr(b'\n', rest) {
            Some(newline) => at += newline + 1,
            None => return raw.len(),
        }
    }
    raw.len()
}

/// One header field: its span with folded lines and the final line break, and the length of
/// its name.
struct Field {
    start: usize,
    end: usize,
    name_len: usize,
}

impl Field {
    fn is(&self, raw: &[u8], name: &str) -> bool {
        raw[self.start..self.start + self.name_len]
            .trim_ascii_end()
            .eq_ignore_ascii_case(name.as_bytes())
    }
}

fn fields(headers: &[u8]) -> Vec<Field> {
    let mut fields: Vec<Field> = Vec::new();
    let mut at = 0;
    while at < headers.len() {
        let end = memchr::memchr(b'\n', &headers[at..]).map_or(headers.len(), |n| at + n + 1);
        let line = &headers[at..end];
        let folded = matches!(line.first(), Some(b' ' | b'\t'));
        match (folded, fields.last_mut()) {
            (true, Some(field)) => field.end = end,
            _ => {
                if let Some(colon) = memchr::memchr(b':', line) {
                    fields.push(Field {
                        start: at,
                        end,
                        name_len: colon,
                    });
                }
            }
        }
        at = end;
    }
    fields
}

/// ASCII text as it is, anything else as one RFC 2047 encoded word.
fn encode_word(text: &str) -> String {
    if text.is_ascii() {
        return text.to_owned();
    }
    let encoded = base64::engine::general_purpose::STANDARD.encode(text);
    format!("=?utf-8?b?{encoded}?=")
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAW: &[u8] = b"Received: from x\r\nFrom: Shop\r\n <shop@example.test>\r\nSubject:  Your order\r\nTo: a@example.test\r\n\r\nFrom: in the body\r\n";

    #[test]
    fn no_rewrite_keeps_every_byte() {
        assert_eq!(rewrite(RAW, Rewrite::default()), RAW);
    }

    #[test]
    fn from_and_subject_change_only_their_lines() {
        let out = rewrite(
            RAW,
            Rewrite {
                from: Some("QA <qa@example.test>"),
                subject_prefix: Some("[staging] "),
            },
        );
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "Received: from x\r\nFrom: QA <qa@example.test>\r\nSubject:  [staging] Your order\r\nTo: a@example.test\r\n\r\nFrom: in the body\r\n"
        );
    }

    #[test]
    fn missing_headers_are_added_with_the_message_line_breaks() {
        let out = rewrite(
            b"To: a@example.test\n\nHi\n",
            Rewrite {
                from: Some("qa@example.test"),
                subject_prefix: Some("Prüfung"),
            },
        );
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "To: a@example.test\nFrom: qa@example.test\nSubject: =?utf-8?b?UHLDvGZ1bmc=?=\n\nHi\n"
        );
    }

    #[test]
    fn the_allowlist_matches_globs_without_case() {
        let patterns = ["*@example.test".to_owned(), "qa+*@corp.test".to_owned()];
        assert!(allowed(&patterns, "Bob@Example.TEST"));
        assert!(allowed(&patterns, "qa+eu@corp.test"));
        assert!(!allowed(&patterns, "qa@corp.test"));
        assert!(!allowed(&patterns, "bob@example.test.evil"));
        assert!(!allowed(&[], "anyone@anywhere.test"));
        assert!(allowed(&["*".to_owned()], "anyone@anywhere.test"));
        assert!(glob("a*b*c", "axxbyyc") && !glob("a*b*c", "axxbyy"));
    }
}
