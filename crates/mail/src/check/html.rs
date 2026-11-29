//! The HTML check: which caniemail features an HTML body uses, and how well each client
//! supports them. A small tokenizer finds elements, attributes, the CSS in `<style>` and
//! `style=""`, and image formats. Comments are skipped, so Outlook's conditional markup only
//! counts as comments.

use std::collections::HashMap;

use mailroom_api::check::{ClientScore, HtmlCheck, HtmlIssue, Severity};

use super::caniemail::{DATASET, Support};

/// The lowest score that passes. Set on the fixture corpus: a bare `<body><p>` scores 75,
/// Laravel's mail template 83, and a mail built on flexbox, grid and `<video>` 74.
pub const PASS_SCORE: u8 = 75;

/// Raised whenever what the check finds or how it scores changes.
const RULES_VERSION: u32 = 1;

/// What a stored report is valid for: the caniemail revision and the rules version. A cache
/// computes a report again when this changes.
pub fn html_check_version() -> String {
    format!("{} {RULES_VERSION}", DATASET.revision)
}

/// Checks an HTML body against the embedded caniemail data.
pub fn html_check(html: &str) -> HtmlCheck {
    let mut found = Found::default();
    scan_html(html, &mut found);
    report(html, &found)
}

/// Each feature found, with the byte offset of its first use.
#[derive(Default)]
struct Found(HashMap<&'static str, usize>);

impl Found {
    fn add(&mut self, slug: &'static str, at: usize) {
        if DATASET.features.contains_key(slug) {
            let first = self.0.entry(slug).or_insert(at);
            *first = (*first).min(at);
        }
    }

    /// `css-<name>` or `html-<name>` when caniemail has it.
    fn add_named(&mut self, prefix: &str, name: &str, at: usize) {
        let slug = format!("{prefix}{name}");
        if let Some((&known, _)) = DATASET.features.get_key_value(slug.as_str()) {
            self.add(known, at);
        }
    }
}

fn report(html: &str, found: &Found) -> HtmlCheck {
    let dataset = &*DATASET;
    let starts = line_starts(html);
    let line = |at: usize| u32::try_from(starts.partition_point(|&start| start <= at)).ok();

    let mut features: Vec<(&'static str, usize)> = found.0.iter().map(|(&s, &a)| (s, a)).collect();
    features.sort_unstable();
    let mut points = 0.0;
    let mut tested = 0u32;
    let mut per_client = vec![(0.0, 0u32, Vec::new(), Vec::new()); dataset.clients.len()];
    let mut issues = Vec::new();
    for &(slug, at) in &features {
        let feature = &dataset.features[slug];
        let mut unsupported = Vec::new();
        let mut partial = Vec::new();
        for (client, support) in feature.support.iter().enumerate() {
            let value = match support {
                Support::Yes => 1.0,
                Support::Partial => 0.5,
                Support::No => 0.0,
                Support::Unknown => continue,
            };
            points += value;
            tested += 1;
            let entry = &mut per_client[client];
            entry.0 += value;
            entry.1 += 1;
            match support {
                Support::No => {
                    unsupported.push(dataset.clients[client].clone());
                    entry.2.push(slug.to_owned());
                }
                Support::Partial => {
                    partial.push(dataset.clients[client].clone());
                    entry.3.push(slug.to_owned());
                }
                _ => {}
            }
        }
        for (severity, clients) in [(Severity::Error, unsupported), (Severity::Warning, partial)] {
            if !clients.is_empty() {
                issues.push(HtmlIssue {
                    feature: slug.to_owned(),
                    title: feature.title.to_owned(),
                    severity,
                    clients,
                    line: line(at),
                });
            }
        }
    }
    issues.sort_by(|a, b| {
        (a.severity, std::cmp::Reverse(a.clients.len()), &a.feature).cmp(&(
            b.severity,
            std::cmp::Reverse(b.clients.len()),
            &b.feature,
        ))
    });
    let mut clients: Vec<ClientScore> = per_client
        .into_iter()
        .zip(&dataset.clients)
        .filter(|((_, tested, _, _), _)| *tested > 0)
        .map(
            |((points, tested, unsupported, partial), client)| ClientScore {
                client: client.clone(),
                score: percent(points, tested),
                unsupported,
                partial,
            },
        )
        .collect();
    // Most unsupported features first: a client caniemail tested on one feature can score 0
    // on it alone. Stable, so ties keep caniemail's order.
    clients.sort_by_key(|client| (std::cmp::Reverse(client.unsupported.len()), client.score));
    let score = if tested == 0 {
        100
    } else {
        percent(points, tested)
    };
    HtmlCheck {
        dataset_revision: dataset.revision.to_owned(),
        score,
        pass: score >= PASS_SCORE,
        features: u32::try_from(features.len()).unwrap_or(u32::MAX),
        issues,
        clients,
    }
}

fn percent(points: f64, tested: u32) -> u8 {
    (points * 100.0 / f64::from(tested)).round() as u8
}

/// Byte offsets where each line starts.
fn line_starts(text: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(memchr::memchr_iter(b'\n', text.as_bytes()).map(|at| at + 1))
        .collect()
}

/// ASCII case-insensitive search from `from`, as a byte offset into `haystack`.
fn find_ci(haystack: &str, needle: &str, from: usize) -> Option<usize> {
    let bytes = haystack.as_bytes().get(from..)?;
    bytes
        .windows(needle.len())
        .position(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
        .map(|at| at + from)
}

fn scan_html(html: &str, found: &mut Found) {
    let bytes = html.as_bytes();
    let mut at = 0;
    while let Some(offset) = memchr::memchr(b'<', &bytes[at..]) {
        let start = at + offset;
        let rest = &html[start..];
        if rest.starts_with("<!--") {
            found.add("html-comments", start);
            at = html[start + 4..]
                .find("-->")
                .map_or(html.len(), |end| start + 4 + end + 3);
            continue;
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            let end = rest.find('>').map_or(html.len(), |end| start + end + 1);
            let declaration = html[start + 2..end.saturating_sub(1).max(start + 2)].trim();
            if declaration.eq_ignore_ascii_case("doctype html") {
                found.add("html-doctype", start);
            }
            at = end;
            continue;
        }
        if rest.starts_with("</") {
            at = rest.find('>').map_or(html.len(), |end| start + end + 1);
            continue;
        }
        let Some(tag) = parse_tag(html, start) else {
            at = start + 1;
            continue;
        };
        element(&tag, found);
        at = tag.end;
        // Raw text: the content runs to the matching end tag.
        if matches!(tag.name.as_str(), "style" | "script" | "textarea" | "title") && !tag.closed {
            let close = format!("</{}", tag.name);
            let end = find_ci(html, &close, at).unwrap_or(html.len());
            if tag.name == "style" {
                stylesheet(&html[at..end], at, found);
            }
            at = end;
        }
    }
}

struct Attribute<'a> {
    name: String,
    value: Option<&'a str>,
    /// Byte offset of the value in the document.
    at: usize,
}

struct Tag<'a> {
    name: String,
    attributes: Vec<Attribute<'a>>,
    start: usize,
    /// Just past the `>`.
    end: usize,
    /// Ends in `/>`.
    closed: bool,
}

impl Tag<'_> {
    fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|attribute| attribute.name == name)
            .map(|attribute| attribute.value.unwrap_or(""))
    }
}

fn parse_tag(html: &str, start: usize) -> Option<Tag<'_>> {
    let bytes = html.as_bytes();
    let mut at = start + 1;
    let name_end = at
        + html[at..]
            .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
            .unwrap_or(html.len() - at);
    let name = &html[at..name_end];
    if !name.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return None;
    }
    let mut tag = Tag {
        name: name.to_ascii_lowercase(),
        attributes: Vec::new(),
        start,
        end: html.len(),
        closed: false,
    };
    at = name_end;
    loop {
        while at < bytes.len() && (bytes[at].is_ascii_whitespace() || bytes[at] == b'/') {
            at += 1;
        }
        if at >= bytes.len() {
            return Some(tag);
        }
        if bytes[at] == b'>' {
            tag.closed = bytes[at - 1] == b'/';
            tag.end = at + 1;
            return Some(tag);
        }
        let name_start = at;
        while at < bytes.len()
            && !matches!(bytes[at], b'=' | b'>' | b'/')
            && !bytes[at].is_ascii_whitespace()
        {
            at += 1;
        }
        let name = html[name_start..at].to_lowercase();
        let mut probe = at;
        while probe < bytes.len() && bytes[probe].is_ascii_whitespace() {
            probe += 1;
        }
        let mut value = None;
        let mut value_at = at;
        if probe < bytes.len() && bytes[probe] == b'=' {
            at = probe + 1;
            while at < bytes.len() && bytes[at].is_ascii_whitespace() {
                at += 1;
            }
            match bytes.get(at) {
                Some(&quote @ (b'"' | b'\'')) => {
                    let end = memchr::memchr(quote, &bytes[at + 1..])
                        .map_or(bytes.len(), |end| at + 1 + end);
                    value = Some(&html[at + 1..end]);
                    value_at = at + 1;
                    at = (end + 1).min(bytes.len());
                }
                _ => {
                    let end = html[at..]
                        .find(|c: char| c.is_whitespace() || c == '>')
                        .map_or(html.len(), |end| at + end);
                    value = Some(&html[at..end]);
                    value_at = at;
                    at = end;
                }
            }
        }
        tag.attributes.push(Attribute {
            name,
            value,
            at: value_at,
        });
    }
}

fn element(tag: &Tag<'_>, found: &mut Found) {
    let at = tag.start;
    let name = tag.name.as_str();
    match name {
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => found.add("html-h1-h6", at),
        "ul" | "ol" | "dl" => found.add("html-lists", at),
        "article" | "aside" | "details" | "figcaption" | "figure" | "footer" | "header"
        | "main" | "mark" | "nav" | "section" | "summary" | "time" => {
            found.add("html-semantics", at);
        }
        "map" | "area" => found.add("html-image-maps", at),
        "button" => match tag
            .attribute("type")
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("reset") => found.add("html-button-reset", at),
            Some("button") => {}
            _ => found.add("html-button-submit", at),
        },
        "input" => {
            let kind = tag.attribute("type").unwrap_or("text").to_ascii_lowercase();
            if matches!(
                kind.as_str(),
                "checkbox" | "hidden" | "radio" | "reset" | "submit" | "text"
            ) {
                found.add_named("html-input-", &kind, at);
            }
        }
        "meta" => {
            let named = tag
                .attribute("name")
                .unwrap_or_default()
                .to_ascii_lowercase();
            if named == "color-scheme" || named == "supported-color-schemes" {
                found.add("html-meta-color-scheme", at);
            }
        }
        "html" if tag.attribute("⚡4email").is_some() || tag.attribute("amp4email").is_some() => {
            found.add("amp", at);
        }
        "img" => {
            found.add("html-img", at);
            if let Some(src) = tag.attribute("src") {
                image(src, at, found);
            }
        }
        _ => found.add_named("html-", name, at),
    }
    for attribute in &tag.attributes {
        let value = attribute.value.unwrap_or_default();
        match attribute.name.as_str() {
            "style" => declarations(value, attribute.at, found),
            "srcset" | "sizes" => {
                found.add("html-srcset", at);
                for candidate in value.split(',') {
                    let url = candidate.split_whitespace().next().unwrap_or_default();
                    image(url, at, found);
                }
            }
            "command" | "commandfor" => found.add("html-command-attribute", at),
            "usemap" => found.add("html-image-maps", at),
            "inert" => found.add("css-inert-attribute", at),
            "href" if name == "a" => {
                let href = value.trim();
                if href.starts_with('#') && href.len() > 1 {
                    found.add("html-anchor-links", at);
                } else if href
                    .get(..7)
                    .is_some_and(|scheme| scheme.eq_ignore_ascii_case("mailto:"))
                {
                    found.add("html-mailto-links", at);
                }
            }
            "align" | "background" | "cellpadding" | "cellspacing" | "dir" | "height"
            | "hidden" | "lang" | "loading" | "popover" | "required" | "role" | "target"
            | "valign" | "width" | "aria-describedby" | "aria-hidden" | "aria-label"
            | "aria-labelledby" | "aria-live" => found.add_named("html-", &attribute.name, at),
            _ => {}
        }
    }
}

/// The image format of a URL, from a `data:` type or the path's extension.
fn image(url: &str, at: usize, found: &mut Found) {
    let url = url.trim();
    let lower = url
        .get(..url.len().min(40))
        .unwrap_or(url)
        .to_ascii_lowercase();
    let format = if let Some(data) = lower.strip_prefix("data:") {
        if data.contains(";base64") {
            found.add("image-base64", at);
        }
        let kind = data.split([';', ',']).next().unwrap_or_default();
        kind.strip_prefix("image/").unwrap_or(kind).to_owned()
    } else {
        let path = url.split(['?', '#']).next().unwrap_or_default();
        let file = path.rsplit('/').next().unwrap_or_default();
        match file.rsplit_once('.') {
            Some((_, extension)) => extension.to_ascii_lowercase(),
            None => return,
        }
    };
    let slug = match format.as_str() {
        "png" => "image-png",
        "jpg" | "jpeg" => "image-jpg",
        "gif" => "image-gif",
        "webp" => "image-webp",
        "avif" => "image-avif",
        "svg" | "svg+xml" => "image-svg",
        "bmp" => "image-bmp",
        "tif" | "tiff" => "image-tiff",
        "ico" | "x-icon" | "vnd.microsoft.icon" => "image-ico",
        "heif" | "heic" => "image-heif",
        "hdr" => "image-hdr",
        "apng" => "image-apng",
        "mp4" | "video/mp4" => "image-mp4",
        _ => return,
    };
    found.add(slug, at);
}

/// The CSS of a `<style>` element, which starts at byte `base` of the document.
fn stylesheet(css: &str, base: usize, found: &mut Found) {
    let mut clean = String::with_capacity(css.len());
    let mut rest = css;
    let mut offset = 0;
    // Comments become spaces of the same length, so offsets stay true.
    while let Some(start) = rest.find("/*") {
        found.add("css-comments", base + offset + start);
        let end = rest[start + 2..]
            .find("*/")
            .map_or(rest.len(), |end| start + 2 + end + 2);
        clean.push_str(&rest[..start]);
        clean.extend(std::iter::repeat_n(' ', end - start));
        offset += end;
        rest = &rest[end..];
    }
    clean.push_str(rest);
    // Old mail hides CSS from ancient clients inside `<!-- -->`.
    let clean = clean.replace("<!--", "    ").replace("-->", "   ");
    rules(&clean, base, Block::Sheet, found);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Block {
    /// A style sheet, or the inside of `@media` and `@supports`.
    Sheet,
    /// The inside of a style rule: declarations, and nested rules.
    Rule,
    /// The inside of `@keyframes`: steps, each with declarations.
    Keyframes,
}

/// Rules and declarations of one block. `base` is the block's offset in the document.
fn rules(css: &str, base: usize, block: Block, found: &mut Found) {
    let bytes = css.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        let start = at;
        let mut depth = 0;
        let mut quote = None;
        // A prelude or a declaration ends at the first `{`, `;` or `}` outside parentheses
        // and strings.
        while at < bytes.len() {
            let byte = bytes[at];
            match quote {
                Some(q) if byte == q => quote = None,
                Some(_) => {}
                None => match byte {
                    b'"' | b'\'' => quote = Some(byte),
                    b'(' => depth += 1,
                    b')' => depth -= 1,
                    b'{' | b';' | b'}' if depth <= 0 => break,
                    _ => {}
                },
            }
            at += 1;
        }
        let text = &css[start..at];
        let trimmed = text.trim_start();
        let text_at = base + start + (text.len() - trimmed.len());
        let trimmed = trimmed.trim_end();
        match bytes.get(at) {
            Some(b'{') => {
                let body_start = at + 1;
                let body_end = matching_brace(bytes, body_start);
                let body = &css[body_start..body_end];
                let body_at = base + body_start;
                if let Some(at_rule) = trimmed.strip_prefix('@') {
                    let name = at_rule
                        .split(|c: char| c.is_whitespace() || c == '(')
                        .next()
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    at_rule_features(&name, at_rule, text_at, found);
                    match name.trim_start_matches("-webkit-") {
                        "keyframes" => rules(body, body_at, Block::Keyframes, found),
                        "font-face" | "page" => rules(body, body_at, Block::Rule, found),
                        _ => rules(body, body_at, Block::Sheet, found),
                    }
                } else if block == Block::Keyframes {
                    rules(body, body_at, Block::Rule, found);
                } else {
                    if block == Block::Rule {
                        found.add("css-nesting", text_at);
                    }
                    selectors(trimmed, text_at, found);
                    rules(body, body_at, Block::Rule, found);
                }
                at = (body_end + 1).min(bytes.len());
            }
            _ => {
                if let Some(at_rule) = trimmed.strip_prefix('@') {
                    let name = at_rule.split_whitespace().next().unwrap_or_default();
                    at_rule_features(&name.to_ascii_lowercase(), at_rule, text_at, found);
                } else if block == Block::Rule && !trimmed.is_empty() {
                    declaration(trimmed, text_at, found);
                }
                at += 1;
            }
        }
    }
}

/// Just before the `}` that closes the block starting at `from`, or the end.
fn matching_brace(bytes: &[u8], from: usize) -> usize {
    let mut depth = 0;
    let mut quote = None;
    for (offset, &byte) in bytes[from..].iter().enumerate() {
        match quote {
            Some(q) if byte == q => quote = None,
            Some(_) => {}
            None => match byte {
                b'"' | b'\'' => quote = Some(byte),
                b'{' => depth += 1,
                b'}' if depth == 0 => return from + offset,
                b'}' => depth -= 1,
                _ => {}
            },
        }
    }
    bytes.len()
}

fn at_rule_features(name: &str, prelude: &str, at: usize, found: &mut Found) {
    match name.trim_start_matches("-webkit-") {
        "media" => {
            found.add("css-at-media", at);
            let prelude = prelude.to_ascii_lowercase();
            for (needle, slug) in [
                ("prefers-color-scheme", "css-at-media-prefers-color-scheme"),
                (
                    "prefers-reduced-motion",
                    "css-at-media-prefers-reduced-motion",
                ),
                ("orientation", "css-at-media-orientation"),
                ("hover", "css-at-media-hover"),
                ("device-pixel-ratio", "css-at-media-device-pixel-ratio"),
            ] {
                if prelude.contains(needle) {
                    found.add(slug, at);
                }
            }
        }
        "font-face" => found.add("css-at-font-face", at),
        "import" => found.add("css-at-import", at),
        "keyframes" => found.add("css-at-keyframes", at),
        "supports" => found.add("css-at-supports", at),
        _ => {}
    }
}

/// A selector list such as `.a > b, #c:hover`.
fn selectors(list: &str, at: usize, found: &mut Found) {
    let parts = split_top_level(list, b',');
    if parts.len() > 1 {
        found.add("css-selector-grouping", at);
    }
    for selector in parts {
        compound_selectors(selector.trim(), at, found);
    }
}

/// Splits at `separator` outside parentheses and brackets.
fn split_top_level(text: &str, separator: u8) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    for (at, &byte) in text.as_bytes().iter().enumerate() {
        match byte {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            _ if byte == separator && depth == 0 => {
                parts.push(&text[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    parts
}

fn compound_selectors(selector: &str, at: usize, found: &mut Found) {
    let bytes = selector.as_bytes();
    let mut i = 0;
    // Class, id and attribute selectors in the current compound, for chaining.
    let mut qualifiers = 0;
    let mut pending_space = false;
    // At the start or after a combinator, whitespace is no descendant combinator.
    let mut after_combinator = true;
    let ident_end = |from: usize| {
        let mut end = from;
        while end < bytes.len()
            && (bytes[end].is_ascii_alphanumeric()
                || matches!(bytes[end], b'-' | b'_')
                || bytes[end] >= 0x80)
        {
            end += 1;
        }
        end
    };
    while i < bytes.len() {
        let byte = bytes[i];
        if byte.is_ascii_whitespace() {
            pending_space = !after_combinator;
            i += 1;
            continue;
        }
        if matches!(byte, b'>' | b'+' | b'~') {
            found.add(
                match byte {
                    b'>' => "css-selector-child",
                    b'+' => "css-selector-adjacent-sibling",
                    _ => "css-selector-general-sibling",
                },
                at,
            );
            pending_space = false;
            after_combinator = true;
            qualifiers = 0;
            i += 1;
            continue;
        }
        after_combinator = false;
        if pending_space {
            found.add("css-selector-descendant", at);
            pending_space = false;
            qualifiers = 0;
        }
        match byte {
            b'.' | b'#' => {
                found.add(
                    if byte == b'.' {
                        "css-selector-class"
                    } else {
                        "css-selector-id"
                    },
                    at,
                );
                qualifiers += 1;
                i = ident_end(i + 1);
            }
            b'[' => {
                found.add("css-selector-attribute", at);
                qualifiers += 1;
                i = selector[i..]
                    .find(']')
                    .map_or(bytes.len(), |end| i + end + 1);
            }
            b'*' => {
                found.add("css-selector-universal", at);
                i += 1;
            }
            b':' => {
                let element = bytes.get(i + 1) == Some(&b':');
                let start = if element { i + 2 } else { i + 1 };
                let end = ident_end(start);
                let name = selector[start..end].to_ascii_lowercase();
                let old_element = matches!(
                    name.as_str(),
                    "before" | "after" | "first-line" | "first-letter"
                );
                if element || old_element {
                    found.add_named("css-pseudo-element-", &name, at);
                } else {
                    found.add_named("css-pseudo-class-", &name, at);
                }
                i = end;
                if bytes.get(i) == Some(&b'(') {
                    let mut depth = 0;
                    while i < bytes.len() {
                        match bytes[i] {
                            b'(' => depth += 1,
                            b')' => {
                                depth -= 1;
                                if depth == 0 {
                                    i += 1;
                                    break;
                                }
                            }
                            _ => {}
                        }
                        i += 1;
                    }
                }
            }
            b'&' => i += 1,
            _ if byte.is_ascii_alphabetic() => {
                found.add("css-selector-type", at);
                i = ident_end(i);
            }
            _ => i += 1,
        }
        if qualifiers == 2 {
            found.add("css-selector-chaining", at);
        }
    }
}

/// Declarations of a `style` attribute.
fn declarations(css: &str, base: usize, found: &mut Found) {
    rules(css, base, Block::Rule, found);
}

/// One `property: value`.
fn declaration(text: &str, at: usize, found: &mut Found) {
    let Some((property, value)) = text.split_once(':') else {
        return;
    };
    let property = property.trim().to_ascii_lowercase();
    if property.starts_with("--") {
        found.add("css-variables", at);
    } else {
        property_features(&property, at, found);
    }
    let mut value = value.trim().to_ascii_lowercase();
    if let Some(important) = value.find("!important") {
        found.add("css-important", at);
        value.truncate(important);
    }
    let value = value.trim();
    match (strip_vendor(&property), value) {
        ("display", "flex" | "inline-flex") => found.add("css-display-flex", at),
        ("display", "grid" | "inline-grid") => found.add("css-display-grid", at),
        ("display", "none") => found.add("css-display-none", at),
        _ => {}
    }
    value_features(value, at, found);
}

/// The caniemail features of a property name.
fn property_features(property: &str, at: usize, found: &mut Found) {
    let name = strip_vendor(property);
    let sides = ["top", "right", "bottom", "left"];
    let logical = ["inline", "block"];
    let ends = ["start", "end"];
    let parts: Vec<&str> = name.split('-').collect();
    let slugs: &[&'static str] = match parts.as_slice() {
        ["margin", side] if sides.contains(side) => &["css-margin"],
        ["padding", side] if sides.contains(side) => &["css-padding"],
        ["margin" | "padding", axis] if logical.contains(axis) => {
            if parts[0] == "margin" {
                &["css-margin-inline-block"]
            } else {
                &["css-padding-inline-block"]
            }
        }
        ["margin" | "padding", "inline", end] if ends.contains(end) => {
            if parts[0] == "margin" {
                &["css-margin-inline-start-end"]
            } else {
                &["css-padding-inline-start-end"]
            }
        }
        ["margin" | "padding", "block", end] if ends.contains(end) => {
            if parts[0] == "margin" {
                &["css-margin-block-start-end"]
            } else {
                &["css-padding-block-start-end"]
            }
        }
        ["border", "width" | "style" | "color"] => &["css-border"],
        ["border", side] | ["border", side, "width" | "style" | "color"]
            if sides.contains(side) =>
        {
            &["css-border"]
        }
        ["border", "top" | "bottom", "left" | "right", "radius"] => &["css-border-radius"],
        ["border", "start" | "end", "start" | "end", "radius"] => &["css-border-radius-logical"],
        ["border", axis] if logical.contains(axis) => &["css-border-inline-block"],
        [
            "border",
            axis,
            "start" | "end" | "color" | "style" | "width",
        ] if logical.contains(axis) => &["css-border-inline-block-longhand"],
        ["border", axis, "start" | "end", "color" | "style" | "width"]
            if logical.contains(axis) =>
        {
            &["css-border-inline-block-individual"]
        }
        ["border", "image", ..] => &["css-border-image"],
        ["block", "size"] => &["css-block-inline-size"],
        ["inline", "size"] => &["css-inline-size", "css-block-inline-size"],
        ["top" | "right" | "bottom" | "left"] => &["css-left-right-top-bottom"],
        ["inset", ..] => &["css-inset"],
        ["gap"]
        | ["row" | "column", "gap"]
        | ["grid", "gap"]
        | ["grid", "row" | "column", "gap"] => &["css-gap"],
        ["grid", "template", ..] => &["css-grid-template"],
        ["columns"] | ["column", "width" | "rule" | "span" | "fill", ..] => {
            &["css-column-layout-properties"]
        }
        ["animation", _, ..] => &["css-animation"],
        ["transition", _, ..] => &["css-transition"],
        ["outline", "color" | "style" | "width"] => &["css-outline"],
        ["overflow", "x" | "y"] => &["css-overflow"],
        ["scroll", "snap", ..] => &["css-scroll-snap"],
        ["text", "emphasis", "color" | "style"] => &["css-text-emphasis"],
        ["transform", "origin" | "style" | "box"] => &["css-transform"],
        ["text", "wrap", "mode" | "style"] => &["css-text-wrap"],
        ["background", "position", "x" | "y"] => &["css-background-position"],
        ["font"] => &["css-font"],
        _ => &[],
    };
    if slugs.is_empty() {
        found.add_named("css-", name, at);
    }
    for slug in slugs {
        found.add(slug, at);
    }
}

/// `-webkit-mask-image` is `mask-image`.
fn strip_vendor(name: &str) -> &str {
    for prefix in ["-webkit-", "-moz-", "-ms-", "-o-"] {
        if let Some(rest) = name.strip_prefix(prefix) {
            return rest;
        }
    }
    name
}

/// Functions, units and keywords in a lowercased value.
fn value_features(value: &str, at: usize, found: &mut Found) {
    let bytes = value.as_bytes();
    let is_ident = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');
    let mut i = 0;
    while i < bytes.len() {
        let byte = bytes[i];
        let previous = i.checked_sub(1).map(|p| bytes[p]);
        let starts_word = previous.is_none_or(|p| !(is_ident(p) || p == b'#' || p == b'.'));
        let starts_number = previous
            .is_none_or(|p| !(p.is_ascii_alphanumeric() || matches!(p, b'_' | b'#' | b'.')));
        let digit = |at: usize| bytes.get(at).is_some_and(u8::is_ascii_digit);
        if starts_number && (digit(i) || (byte == b'.' && digit(i + 1))) {
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            let unit_start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'%') {
                i += 1;
            }
            let slug = match &value[unit_start..i] {
                "%" => "css-unit-percent",
                "px" => "css-unit-px",
                "em" => "css-unit-em",
                "rem" => "css-unit-rem",
                "pt" => "css-unit-pt",
                "pc" => "css-unit-pc",
                "ch" => "css-unit-ch",
                "ex" => "css-unit-ex",
                "cm" => "css-unit-cm",
                "mm" => "css-unit-mm",
                "in" => "css-unit-in",
                "vh" => "css-unit-vh",
                "vw" => "css-unit-vw",
                "vmin" => "css-unit-vmin",
                "vmax" => "css-unit-vmax",
                _ => "",
            };
            if !slug.is_empty() {
                found.add(slug, at);
            }
            continue;
        }
        if starts_word && byte == b'-' && (digit(i + 1) || bytes.get(i + 1) == Some(&b'.')) {
            // A sign: the number starts after it.
            i += 1;
            continue;
        }
        if starts_word && (byte.is_ascii_alphabetic() || byte == b'-') {
            let start = i;
            while i < bytes.len() && is_ident(bytes[i]) {
                i += 1;
            }
            let word = strip_vendor(&value[start..i]);
            if bytes.get(i) == Some(&b'(') {
                let close = value[i..].find(')').map_or(value.len(), |end| i + end);
                function(word, &value[i + 1..close], at, found);
                // Arguments are scanned too, so `rgba()` inside a gradient counts. A URL is
                // not CSS, so it is skipped.
                i = if word == "url" { close } else { i + 1 };
                continue;
            }
            match word {
                "initial" => found.add("css-unit-initial", at),
                "system-ui" | "ui-serif" | "ui-sans-serif" | "ui-rounded" | "ui-monospace" => {
                    found.add("css-sytem-ui", at);
                }
                "fit-content" | "min-content" | "max-content" => {
                    found.add("css-intrinsic-size", at)
                }
                _ => {}
            }
            continue;
        }
        i += 1;
    }
}

fn function(name: &str, arguments: &str, at: usize, found: &mut Found) {
    let slug = match name {
        "rgb" => "css-rgb",
        "rgba" => "css-rgba",
        "calc" => "css-unit-calc",
        "clamp" => "css-function-clamp",
        "min" => "css-function-min",
        "max" => "css-function-max",
        "light-dark" => "css-function-light-dark",
        "lch" | "oklch" | "lab" | "oklab" => "css-modern-color",
        "linear-gradient" | "repeating-linear-gradient" => "css-linear-gradient",
        "radial-gradient" | "repeating-radial-gradient" => "css-radial-gradient",
        "conic-gradient" | "repeating-conic-gradient" => "css-conic-gradient",
        "var" => "css-variables",
        "url" => {
            image(arguments.trim().trim_matches(['"', '\'']), at, found);
            return;
        }
        _ => return,
    };
    found.add(slug, at);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn features(html: &str) -> Vec<&'static str> {
        let mut found = Found::default();
        scan_html(html, &mut found);
        let mut slugs: Vec<_> = found.0.into_keys().collect();
        slugs.sort_unstable();
        slugs
    }

    #[test]
    fn finds_elements_attributes_and_css() {
        let html = r##"<!DOCTYPE html><html lang="en"><head>
<style>/* x */ @media (prefers-color-scheme: dark) { .a.b > p:hover, #c::before { color: rgba(0,0,0,.5) !important; } }</style>
</head><body><!--[if mso]><table><![endif]-->
<div style="display:flex; margin-top: 10px; --gap: 1rem"><a href="mailto:a@b.test">x</a>
<img src="https://x.test/logo.PNG?v=2" width="20"></div></body></html>"##;
        assert_eq!(
            features(html),
            [
                "css-at-media",
                "css-at-media-prefers-color-scheme",
                "css-comments",
                "css-display",
                "css-display-flex",
                "css-important",
                "css-margin",
                "css-pseudo-class-hover",
                "css-pseudo-element-before",
                "css-rgba",
                "css-selector-chaining",
                "css-selector-child",
                "css-selector-class",
                "css-selector-grouping",
                "css-selector-id",
                "css-selector-type",
                "css-unit-px",
                "css-unit-rem",
                "css-variables",
                "html-body",
                "html-comments",
                "html-div",
                "html-doctype",
                "html-img",
                "html-lang",
                "html-mailto-links",
                "html-style",
                "html-width",
                "image-png",
            ]
        );
    }

    #[test]
    fn scores_count_partial_support_half_and_skip_untested_clients() {
        let check = html_check("<div style=\"display:flex\">x</div>");
        let flex = check
            .issues
            .iter()
            .find(|issue| issue.feature == "css-display-flex" && issue.severity == Severity::Error)
            .unwrap();
        assert!(
            flex.clients
                .iter()
                .any(|client| client == "Outlook Windows")
        );
        assert_eq!(flex.line, Some(1));
        let windows = check
            .clients
            .iter()
            .find(|c| c.client == "Outlook Windows")
            .unwrap();
        assert!(windows.unsupported.contains(&"css-display-flex".to_owned()));
        assert_eq!(check.pass, check.score >= PASS_SCORE);
    }

    #[test]
    fn every_mapped_slug_is_in_the_dataset() {
        // `Found::add` drops slugs caniemail lacks, so a typo would hide a feature.
        let source = include_str!("html.rs");
        let body = source.split("#[cfg(test)]").next().unwrap();
        for quoted in body.split('"').skip(1).step_by(2) {
            let is_slug = ["css-", "html-", "image-"]
                .iter()
                .any(|prefix| quoted.starts_with(prefix) && quoted.len() > prefix.len())
                && !quoted.ends_with('-')
                || quoted == "amp";
            if is_slug {
                assert!(
                    DATASET.features.contains_key(quoted),
                    "{quoted} is not a caniemail feature"
                );
            }
        }
    }
}
