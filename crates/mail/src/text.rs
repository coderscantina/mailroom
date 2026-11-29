//! Text lines: the form of a body that the snippet, the `html_text` search column and the
//! extractors read (mail model, "Text for search and extraction").

use memchr::{memchr, memmem};

/// Elements removed together with their content.
pub(crate) const DROPPED: [&str; 4] = ["head", "title", "style", "script"];

/// Elements whose start and end tags break the line.
const BLOCKS: [&str; 37] = [
    "address",
    "article",
    "aside",
    "blockquote",
    "br",
    "center",
    "dd",
    "div",
    "dl",
    "dt",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "li",
    "main",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "tr",
    "ul",
];

/// Characters removed before whitespace is collapsed: zero-width space, non-joiner and
/// joiner, word joiner, byte order mark and combining grapheme joiner.
const INVISIBLE: [char; 6] = [
    '\u{200b}', '\u{200c}', '\u{200d}', '\u{2060}', '\u{feff}', '\u{034f}',
];

/// The text lines of a text body, joined by `\n`: line breaks normalized, invisible
/// characters removed, whitespace runs collapsed, lines trimmed and empty lines dropped.
pub fn text_lines(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split(['\n', '\r']) {
        push_line(&mut out, line);
    }
    out
}

/// The text lines of an HTML body, joined by `\n`. `head`, `title`, `style`, `script` and
/// comments are removed, block elements break the line, other tags vanish and character
/// references are decoded.
pub fn html_lines(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let mut line = String::new();
    let mut rest = html;
    while let Some(open) = memchr(b'<', rest.as_bytes()) {
        push_text(&mut line, &rest[..open]);
        let tag = &rest[open..];
        let Some(markup) = Markup::read(tag) else {
            line.push('<');
            rest = &tag[1..];
            continue;
        };
        rest = &tag[markup.len..];
        let name = markup.name.to_ascii_lowercase();
        if !markup.closing && DROPPED.contains(&name.as_str()) {
            rest = skip_element(rest, &name);
        } else if BLOCKS.contains(&name.as_str()) {
            push_line(&mut out, &line);
            line.clear();
        }
    }
    push_text(&mut line, rest);
    push_line(&mut out, &line);
    out
}

/// At most `max` characters of `lines` as one line, for the snippet.
pub fn snippet(lines: &str, max: usize) -> String {
    lines
        .chars()
        .take(max)
        .map(|c| if c == '\n' { ' ' } else { c })
        .collect()
}

/// Appends `line` to `out` in its normalized form, after a `\n` when `out` has lines already.
/// Adds nothing for a line without text.
fn push_line(out: &mut String, line: &str) {
    let start = out.len();
    let mut pending_space = false;
    for c in line.chars() {
        if INVISIBLE.contains(&c) {
            continue;
        }
        if c.is_whitespace() {
            pending_space = true;
            continue;
        }
        if out.len() == start {
            if start > 0 {
                out.push('\n');
            }
        } else if pending_space {
            out.push(' ');
        }
        pending_space = false;
        out.push(c);
    }
}

/// Appends the text between two tags, character references decoded.
fn push_text(line: &mut String, text: &str) {
    if !text.is_empty() {
        line.push_str(&html_escape::decode_html_entities(text));
    }
}

/// A tag, comment or declaration at the start of the input.
pub(crate) struct Markup<'a> {
    /// Empty for comments, declarations and processing instructions.
    pub name: &'a str,
    pub closing: bool,
    /// Bytes up to and including the closing `>`, or the rest of the input without one.
    pub len: usize,
}

impl<'a> Markup<'a> {
    /// `input` starts with `<`. `None` when that `<` is plain text.
    pub fn read(input: &'a str) -> Option<Self> {
        let bytes = input.as_bytes();
        if input.starts_with("<!--") {
            let len = memmem::find(&bytes[4..], b"-->").map_or(bytes.len(), |end| end + 7);
            return Some(Self::other(len));
        }
        match bytes.get(1)? {
            b'!' | b'?' => Some(Self::other(
                memchr(b'>', bytes).map_or(bytes.len(), |end| end + 1),
            )),
            b'/' => Self::element(input, 2, true),
            _ => Self::element(input, 1, false),
        }
    }

    fn other(len: usize) -> Self {
        Self {
            name: "",
            closing: false,
            len,
        }
    }

    fn element(input: &'a str, name_start: usize, closing: bool) -> Option<Self> {
        let bytes = input.as_bytes();
        if !bytes.get(name_start)?.is_ascii_alphabetic() {
            return None;
        }
        let name_len = bytes[name_start..]
            .iter()
            .take_while(|b| b.is_ascii_alphanumeric())
            .count();
        // The tag ends at the first `>` outside a quoted attribute value.
        let mut quote = None;
        let mut len = bytes.len();
        for (i, &byte) in bytes.iter().enumerate().skip(name_start + name_len) {
            match (quote, byte) {
                (None, b'>') => {
                    len = i + 1;
                    break;
                }
                (None, b'"' | b'\'') => quote = Some(byte),
                (Some(open), _) if open == byte => quote = None,
                _ => {}
            }
        }
        Some(Self {
            name: &input[name_start..name_start + name_len],
            closing,
            len,
        })
    }
}

/// The value of attribute `name` (lowercase) in a start tag, as written: character references
/// are not decoded. `tag` is the tag from its `<` to its `>`. `None` when the tag lacks it.
pub(crate) fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let bytes = tag.as_bytes();
    // Past `<` and the element name.
    let mut at = 1 + bytes[1..]
        .iter()
        .take_while(|b| b.is_ascii_alphanumeric())
        .count();
    loop {
        while at < bytes.len() && (bytes[at].is_ascii_whitespace() || bytes[at] == b'/') {
            at += 1;
        }
        if at >= bytes.len() || bytes[at] == b'>' {
            return None;
        }
        let start = at;
        while at < bytes.len()
            && !matches!(bytes[at], b'=' | b'>' | b'/')
            && !bytes[at].is_ascii_whitespace()
        {
            at += 1;
        }
        let key = &tag[start..at];
        while at < bytes.len() && bytes[at].is_ascii_whitespace() {
            at += 1;
        }
        let mut value = "";
        if bytes.get(at) == Some(&b'=') {
            at += 1;
            while at < bytes.len() && bytes[at].is_ascii_whitespace() {
                at += 1;
            }
            match bytes.get(at) {
                Some(&quote @ (b'"' | b'\'')) => {
                    let end =
                        memchr(quote, &bytes[at + 1..]).map_or(bytes.len(), |end| at + 1 + end);
                    value = &tag[at + 1..end];
                    at = (end + 1).min(bytes.len());
                }
                _ => {
                    let start = at;
                    while at < bytes.len() && bytes[at] != b'>' && !bytes[at].is_ascii_whitespace()
                    {
                        at += 1;
                    }
                    value = &tag[start..at];
                }
            }
        }
        if key.eq_ignore_ascii_case(name) {
            return Some(value);
        }
    }
}

/// Skips to after the end tag of `name` (lowercase), or to the end of the input without one.
pub(crate) fn skip_element<'a>(input: &'a str, name: &str) -> &'a str {
    let bytes = input.as_bytes();
    let mut from = 0;
    while let Some(found) = memmem::find(&bytes[from..], b"</") {
        let at = from + found;
        let after = &bytes[at + 2..];
        let named = after.len() >= name.len()
            && after[..name.len()].eq_ignore_ascii_case(name.as_bytes())
            && !after
                .get(name.len())
                .is_some_and(|b| b.is_ascii_alphanumeric());
        if named {
            let end = memchr(b'>', after).map_or(bytes.len(), |end| at + 2 + end + 1);
            return &input[end..];
        }
        from = at + 2;
    }
    ""
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_lines_normalize_whitespace_and_invisible_characters() {
        let text = "  Hello\u{200b}   world \r\n\r\n\u{feff}second\tline\rthird\u{a0}one\n   \n";
        assert_eq!(text_lines(text), "Hello world\nsecond line\nthird one");
        assert_eq!(text_lines(" \r\n "), "");
    }

    #[test]
    fn html_lines_break_at_block_elements_only() {
        let html = "<html><head><title>T</title><style>p{}</style></head><body>\
            <!-- note --><h1>Big&nbsp;news</h1><p>We <b>ship</b>ped\nit &amp; more.</p>\
            <script>if (a < b) { alert('</p>') }</script>\
            <table><tr><td>Code</td><td>482913</td></tr></table>one<br>two</body></html>";
        assert_eq!(
            html_lines(html),
            "Big news\nWe shipped it & more.\nCode\n482913\none\ntwo"
        );
    }

    #[test]
    fn html_lines_survive_broken_markup() {
        assert_eq!(html_lines("a < b and <3"), "a < b and <3");
        assert_eq!(html_lines("<p title=\"a > b\">x</p>"), "x");
        assert_eq!(html_lines("text<style>never closed"), "text");
        assert_eq!(html_lines("text<!-- never closed"), "text");
        assert_eq!(html_lines("<p>cut <a href=\"x"), "cut");
    }

    #[test]
    fn snippet_cuts_at_characters() {
        assert_eq!(snippet("äöü\nabc", 5), "äöü a");
    }
}
