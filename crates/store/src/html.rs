//! The HTML body as the sandboxed viewer gets it (`GET /api/messages/{id}/html`): `cid:`
//! images inlined as `data:` URLs and every link opening in a new tab. The server adds the
//! Content-Security-Policy that keeps scripts and remote content out.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use mailroom_mail::Mail;

/// What links get, ahead of their own attributes so these win.
const LINK_ATTRIBUTES: &str = r#" target="_blank" rel="noopener noreferrer""#;

/// The viewer's HTML, or `None` when the message has no HTML body.
pub(crate) fn viewer_html(mail: &Mail<'_>) -> Option<String> {
    let html = mail.html()?;
    let (_, attachments) = mail.structure();
    let image = |cid: &str| {
        let attachment = attachments.iter().find(|attachment| {
            attachment
                .content_id
                .as_deref()
                .is_some_and(|known| known.eq_ignore_ascii_case(cid))
        })?;
        let body = mail.part_body(&attachment.part)?;
        Some(format!(
            "data:{};base64,{}",
            body.content_type,
            STANDARD.encode(&body.bytes)
        ))
    };
    Some(target_links(&inline_cids(&html, image)))
}

/// Replaces each `cid:` URL that `lookup` knows. A URL starts after a quote, `(`, `=` or
/// whitespace and ends at a quote, `)`, `>` or whitespace.
fn inline_cids(html: &str, lookup: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = find_ascii_ci(rest, "cid:") {
        let starts_url = rest[..at]
            .chars()
            .next_back()
            .is_none_or(|c| matches!(c, '"' | '\'' | '(' | '=') || c.is_whitespace());
        let tail = &rest[at + 4..];
        let end = tail
            .find(|c: char| matches!(c, '"' | '\'' | ')' | '>' | '<') || c.is_whitespace())
            .unwrap_or(tail.len());
        let replaced = starts_url.then(|| lookup(&tail[..end])).flatten();
        out.push_str(&rest[..at]);
        match replaced {
            Some(url) => out.push_str(&url),
            None => out.push_str(&rest[at..at + 4 + end]),
        }
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

/// Adds `target="_blank" rel="noopener noreferrer"` to every `<a>` start tag.
fn target_links(html: &str) -> String {
    let mut out = String::with_capacity(html.len() + 64);
    let mut rest = html;
    while let Some(at) = find_ascii_ci(rest, "<a") {
        let after = rest[at + 2..].chars().next();
        out.push_str(&rest[..at + 2]);
        if after.is_some_and(|c| c.is_ascii_whitespace() || c == '>' || c == '/') {
            out.push_str(LINK_ATTRIBUTES);
        }
        rest = &rest[at + 2..];
    }
    out.push_str(rest);
    out
}

/// The byte offset of the first ASCII case-insensitive match of `needle`, which is ASCII.
fn find_ascii_ci(haystack: &str, needle: &str) -> Option<usize> {
    haystack
        .as_bytes()
        .windows(needle.len())
        .position(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_cid_urls_become_data_urls() {
        let lookup = |cid: &str| (cid == "logo@x").then(|| "data:image/png;base64,AA".to_owned());
        let html = r#"<img src="cid:logo@x"><img src='CID:other'><p>see cid:logo@x</p><td style="background:url(cid:logo@x)">"#;
        assert_eq!(
            inline_cids(html, lookup),
            r#"<img src="data:image/png;base64,AA"><img src='CID:other'><p>see data:image/png;base64,AA</p><td style="background:url(data:image/png;base64,AA)">"#
        );
        assert_eq!(inline_cids("acid:logo@x", lookup), "acid:logo@x");
    }

    #[test]
    fn links_open_in_a_new_tab() {
        assert_eq!(
            target_links(r#"<A HREF="https://x.test">x</A><abbr>y</abbr><a>z</a>"#),
            r#"<A target="_blank" rel="noopener noreferrer" HREF="https://x.test">x</A><abbr>y</abbr><a target="_blank" rel="noopener noreferrer">z</a>"#
        );
    }
}
