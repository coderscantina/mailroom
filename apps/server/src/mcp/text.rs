//! Bodies sized for an agent's context (API contract, "Body caps"): HTML as plain text, and
//! a cut at a character limit with a note that says how to get the rest.

use mailroom_api::Id;

/// The final characters of a cut body in which a line break is looked for to cut at.
const CUT_WINDOW: usize = 200;

/// Elements dropped with their content.
const DROPPED: [&str; 4] = ["script", "style", "head", "title"];

/// Elements that start a paragraph: a blank line before and after.
const PARAGRAPHS: [&str; 12] = [
    "p",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "blockquote",
    "ul",
    "ol",
    "table",
    "pre",
];

/// Elements that break the line.
const LINES: [&str; 17] = [
    "div",
    "li",
    "tr",
    "hr",
    "dd",
    "dt",
    "dl",
    "section",
    "article",
    "header",
    "footer",
    "main",
    "nav",
    "aside",
    "address",
    "figure",
    "figcaption",
];

/// Characters an agent never needs: zero-width space, non-joiner and joiner, word joiner,
/// byte order mark, combining grapheme joiner and soft hyphen. Newsletters pad with them.
const INVISIBLE: [char; 7] = [
    '\u{200b}', '\u{200c}', '\u{200d}', '\u{2060}', '\u{feff}', '\u{034f}', '\u{00ad}',
];

/// An HTML body as text: `script`, `style` and `head` dropped, links as `text (url)` or the
/// bare URL when the text is the URL, images as `[image: alt]` or nothing without alt text,
/// table cells separated by ` | ` and rows by line breaks. Whitespace runs collapse, at most
/// one blank line follows another, and lines are never wrapped.
pub fn html_to_text(html: &str) -> String {
    let mut out = Out::default();
    // Open `<a>` elements: their URL and where their text starts in the output.
    let mut anchors: Vec<(String, usize)> = Vec::new();
    // The cell count of the current row, one entry per open table.
    let mut cells: Vec<usize> = Vec::new();
    let mut rest = html;
    while let Some(open) = rest.find('<') {
        out.text(&rest[..open]);
        rest = &rest[open..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
            continue;
        }
        let Some(tag) = Tag::read(rest) else {
            out.text("<");
            rest = &rest[1..];
            continue;
        };
        rest = &rest[tag.len..];
        let name = tag.name.as_str();
        if !tag.closing && DROPPED.contains(&name) {
            rest = skip_element(rest, name);
            continue;
        }
        match (name, tag.closing) {
            ("a", false) => anchors.push((tag.attr("href").unwrap_or_default(), out.mark())),
            ("a", true) => {
                if let Some((url, start)) = anchors.pop() {
                    out.link(&url, start);
                }
            }
            ("img", false) => {
                let alt = tag.attr("alt").unwrap_or_default();
                if !alt.trim().is_empty() {
                    out.text(&format!("[image: {}]", alt.trim()));
                }
            }
            ("br", _) => out.line_break(),
            ("table", false) => {
                out.paragraph();
                cells.push(0);
            }
            ("table", true) => {
                cells.pop();
                out.paragraph();
            }
            ("tr", _) => {
                if let Some(count) = cells.last_mut() {
                    *count = 0;
                }
                out.end_line();
            }
            ("td" | "th", false) => {
                if let Some(count) = cells.last_mut() {
                    if *count > 0 {
                        out.separator(" | ");
                    }
                    *count += 1;
                }
            }
            (name, _) if PARAGRAPHS.contains(&name) => out.paragraph(),
            (name, _) if LINES.contains(&name) => out.end_line(),
            _ => {}
        }
    }
    out.text(rest);
    out.finish()
}

/// Cuts `body` at `max_chars` characters, at its last line break within the final 200 when
/// there is one, and ends it with a note naming how much is missing. `None` when it fits.
pub fn cap(body: &str, max_chars: usize, id: Id) -> Option<String> {
    let total = body.chars().count();
    if total <= max_chars {
        return None;
    }
    let byte_at = |chars: usize| {
        body.char_indices()
            .nth(chars)
            .map_or(body.len(), |(i, _)| i)
    };
    let end = byte_at(max_chars);
    let window = byte_at(max_chars.saturating_sub(CUT_WINDOW));
    let cut = body[window..end]
        .rfind('\n')
        .map_or(end, |line_break| window + line_break);
    let kept = body[..cut].chars().count();
    Some(format!(
        "{}\n[truncated: {} more characters. Call get_message with a higher max_chars or fetch /api/messages/{id}/raw]",
        &body[..cut],
        total - kept
    ))
}

/// Cuts `text` at `max_chars` characters, without a note. `None` when it fits.
pub fn cut(text: &str, max_chars: usize) -> Option<String> {
    let (end, _) = text.char_indices().nth(max_chars)?;
    Some(text[..end].to_owned())
}

/// Skips past the end tag of `name`, or to the end when it never closes.
fn skip_element<'a>(rest: &'a str, name: &str) -> &'a str {
    let lower = rest.to_ascii_lowercase();
    let end = format!("</{name}");
    match lower.find(&end) {
        Some(at) => rest[at..]
            .find('>')
            .map_or("", |close| &rest[at + close + 1..]),
        None => "",
    }
}

/// The text being built, with whitespace collapsed as it is written.
#[derive(Default)]
struct Out {
    text: String,
    /// Whitespace was seen since the last character written.
    space: bool,
}

impl Out {
    fn text(&mut self, raw: &str) {
        let decoded = html_escape::decode_html_entities(raw);
        for c in decoded.chars() {
            if INVISIBLE.contains(&c) {
                continue;
            }
            if c.is_whitespace() {
                self.space = true;
                continue;
            }
            if self.space && !self.text.is_empty() && !self.text.ends_with('\n') {
                self.text.push(' ');
            }
            self.space = false;
            self.text.push(c);
        }
    }

    /// Where the next written text starts.
    fn mark(&self) -> usize {
        self.text.len()
    }

    /// Closes a link whose text started at `start`.
    fn link(&mut self, url: &str, start: usize) {
        let url = url.trim();
        if url.is_empty() {
            return;
        }
        let text = self.text.get(start..).unwrap_or_default().trim();
        if text.is_empty() {
            self.text(url);
        } else if text != url {
            self.text.push_str(" (");
            self.text.push_str(url);
            self.text.push(')');
        }
    }

    fn separator(&mut self, separator: &str) {
        self.trim_end();
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text.push_str(separator);
        }
        self.space = false;
    }

    fn end_line(&mut self) {
        self.trim_end();
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text.push('\n');
        }
        self.space = false;
    }

    /// A `<br>`: a line break, which may leave one blank line.
    fn line_break(&mut self) {
        self.trim_end();
        if !self.text.is_empty() && !self.text.ends_with("\n\n") {
            self.text.push('\n');
        }
        self.space = false;
    }

    fn paragraph(&mut self) {
        self.end_line();
        if !self.text.is_empty() && !self.text.ends_with("\n\n") {
            self.text.push('\n');
        }
    }

    fn trim_end(&mut self) {
        let trimmed = self.text.trim_end_matches([' ', '\t']).len();
        self.text.truncate(trimmed);
    }

    fn finish(self) -> String {
        self.text.trim().to_owned()
    }
}

/// A start or end tag with its lowercased name and raw attributes.
struct Tag<'a> {
    name: String,
    closing: bool,
    attrs: &'a str,
    /// Bytes from `<` through `>`.
    len: usize,
}

impl<'a> Tag<'a> {
    /// Reads the tag at the start of `input`, which begins with `<`. `None` when it is not
    /// a tag, such as `a < b`. Declarations like `<!DOCTYPE html>` read as a tag without a
    /// known name.
    fn read(input: &'a str) -> Option<Self> {
        let after = &input[1..];
        let (closing, body) = match after.strip_prefix('/') {
            Some(body) => (true, body),
            None => (false, after),
        };
        let first = body.chars().next()?;
        if !(first.is_ascii_alphabetic() || first == '!' || first == '?') {
            return None;
        }
        let name_len = body
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '!' || c == '?' || c == '-'))
            .unwrap_or(body.len());
        let close = tag_end(&body[name_len..])? + name_len;
        Some(Self {
            name: body[..name_len].to_ascii_lowercase(),
            closing,
            attrs: &body[name_len..close],
            len: input.len() - body.len() + close + 1,
        })
    }

    /// The decoded value of attribute `name`.
    fn attr(&self, name: &str) -> Option<String> {
        let mut rest = self.attrs;
        loop {
            rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
            if rest.is_empty() {
                return None;
            }
            let key_len = rest
                .find(|c: char| c.is_whitespace() || c == '=' || c == '/')
                .unwrap_or(rest.len());
            let key = &rest[..key_len];
            rest = rest[key_len..].trim_start();
            let mut value = "";
            if let Some(after) = rest.strip_prefix('=') {
                let after = after.trim_start();
                let (raw, next) = match after.chars().next() {
                    Some(quote @ ('"' | '\'')) => {
                        let inner = &after[1..];
                        let end = inner.find(quote).unwrap_or(inner.len());
                        (&inner[..end], inner.get(end + 1..).unwrap_or_default())
                    }
                    _ => {
                        let end = after.find(char::is_whitespace).unwrap_or(after.len());
                        (&after[..end], &after[end..])
                    }
                };
                value = raw;
                rest = next;
            }
            if key.eq_ignore_ascii_case(name) {
                return Some(html_escape::decode_html_entities(value).into_owned());
            }
        }
    }
}

/// The offset of the `>` that ends a tag, skipping quoted attribute values.
fn tag_end(attrs: &str) -> Option<usize> {
    let mut quote = None;
    for (at, c) in attrs.char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(open), c) if c == open => quote = None,
            (None, '>') => return Some(at),
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_becomes_text_with_links_images_and_cells() {
        let html = r#"<!DOCTYPE html><html><head><title>Hi</title><style>p{color:red}</style></head>
            <body><script>alert(1)</script>
            <h1>Reset&nbsp;your   password</h1>
            <p>Click <a href="https://shop.test/reset?a=1&amp;b=2">here</a> or open
            <a href="https://shop.test/x">https://shop.test/x</a>.</p>
            <img src="https://track.test/p.gif" alt=""><img src="logo.png" alt="Shop logo">
            <!-- a comment -->
            <table><tr><td>Item</td><td>Price</td></tr><tr><td>Hat</td><td>$5</td></tr></table>
            <p>Bye<br><br><br>Team</p></body></html>"#;
        assert_eq!(
            html_to_text(html),
            "Reset your password\n\n\
             Click here (https://shop.test/reset?a=1&b=2) or open https://shop.test/x.\n\n\
             [image: Shop logo]\n\n\
             Item | Price\nHat | $5\n\n\
             Bye\n\nTeam"
        );
    }

    #[test]
    fn a_cut_body_ends_at_a_line_break_with_a_note() {
        let id: Id = "01JDXK3M8Q2V7T5R9W4Y6Z0ABC".parse().unwrap();
        let body = format!("{}\n{}", "a".repeat(90), "ü".repeat(30));
        assert_eq!(cap(&body, 200, id), None);
        assert_eq!(
            cap(&body, 100, id).unwrap(),
            format!(
                "{}\n[truncated: 31 more characters. Call get_message with a higher max_chars \
                 or fetch /api/messages/01JDXK3M8Q2V7T5R9W4Y6Z0ABC/raw]",
                "a".repeat(90)
            )
        );
        // Without a line break near the end it cuts at the limit, on a character boundary.
        let cut = cap(&"ü".repeat(300), 250, id).unwrap();
        assert!(cut.starts_with(&format!("{}\n[truncated: 50 more", "ü".repeat(250))));
    }
}
