//! MIME parsing on top of `mail-parser`: the parts tree with IMAP-style ids, body and
//! attachment selection, decoding, parse errors and what ingest stores (mail model, "Stored
//! message"). `mail-parser` finds the structure and reads the header fields. The rules that
//! differ from its defaults (which part is a body, lenient base64, charsets by the Encoding
//! Standard) are applied here.

use std::borrow::Cow;
use std::fmt::Write as _;

use mail_parser::{
    AddressList, Encoding, HeaderForm, HeaderName, Headers, MessageParser, MessagePart, PartFlags,
    PartId, PartKind,
};
use mailroom_api::{Address, InboxName, Timestamp};
use sha2::{Digest, Sha256};

use crate::decode::{self, Base64};
use crate::extract::{Extracted, extract};
use crate::params::extended_filename;
use crate::tags::{normalize_tag, plus_tags};
use crate::text::{html_lines, snippet, text_lines};

/// The longest snippet, in characters.
const SNIPPET_CHARS: usize = 200;

/// The first MIME defect found in a message. Parsing goes on past it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    /// A `multipart/*` part without a `boundary` parameter, read as `text/plain`.
    MissingBoundary,
    /// A multipart body that ends without its closing delimiter.
    UnterminatedMultipart,
    /// A base64 body with characters outside the alphabet or an incomplete last group.
    InvalidBase64,
    /// The text or HTML body names a charset the Encoding Standard does not know.
    UnknownCharset,
}

impl ParseError {
    /// The stable code the API returns as `parse_error`.
    pub fn code(self) -> &'static str {
        match self {
            Self::MissingBoundary => "missing_boundary",
            Self::UnterminatedMultipart => "unterminated_multipart",
            Self::InvalidBase64 => "invalid_base64",
            Self::UnknownCharset => "unknown_charset",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Disposition {
    Inline,
    Attachment,
}

impl Disposition {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Inline => "inline",
            Self::Attachment => "attachment",
        }
    }
}

/// One node of the parts tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// The dotted MIME path as in IMAP: `1`, `2.1`, and `0` for a multipart message root.
    pub part: String,
    /// Lowercase `type/subtype`. `text/plain` without a `Content-Type`.
    pub content_type: String,
    /// The declared charset, lowercased.
    pub charset: Option<String>,
    pub disposition: Option<Disposition>,
    pub filename: Option<String>,
    /// Without angle brackets.
    pub content_id: Option<String>,
    /// Decoded bytes of a part with a body, the sum of the children for a multipart.
    pub size: u32,
    /// Hex sha256 of the decoded bytes. `None` for a multipart.
    pub sha256: Option<String>,
    pub children: Vec<Part>,
}

/// A part that is not a body of the message: every other leaf, and each `message/rfc822`
/// part as a whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    pub part: String,
    pub filename: Option<String>,
    pub content_type: String,
    pub content_id: Option<String>,
    /// Shown inside the message: it has a content id and is not marked as an attachment.
    pub inline: bool,
    pub size: u32,
    pub sha256: String,
}

/// One part's body after its transfer encoding, as `GET /api/messages/{id}/parts/{part}`
/// serves it. Text keeps its declared charset: the bytes are not converted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartBody<'m> {
    pub content_type: String,
    pub charset: Option<String>,
    pub filename: Option<String>,
    pub bytes: Cow<'m, [u8]>,
}

/// What ingest stores about a message besides its raw bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ingest {
    /// The `Date` header in UTC, `None` when it is missing or does not parse.
    pub date: Option<Timestamp>,
    /// Without angle brackets.
    pub message_id: Option<String>,
    pub from: Option<Address>,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    /// The `Bcc` header, then envelope recipients that are in none of To, Cc and Bcc.
    pub bcc: Vec<Address>,
    pub reply_to: Vec<Address>,
    /// Decoded and trimmed, empty without a `Subject`.
    pub subject: String,
    pub snippet: String,
    /// Attachments that are not inline.
    pub attachment_count: u32,
    pub has_html: bool,
    pub parse_error: Option<ParseError>,
    /// The normalized `X-Inbox` header, which routes ahead of the SMTP username.
    pub x_inbox: Option<InboxName>,
    /// Tags from the recipients' plus-addresses, used when the inbox has them on.
    pub plus_tags: Vec<String>,
    /// Tags from the `X-Tags` headers.
    pub header_tags: Vec<String>,
    /// The text body, for the `text` search column.
    pub text: String,
    /// The text lines of the HTML body, for the `html_text` search column.
    pub html_text: String,
    /// Every header but the trace headers as a `Name: value` line, decoded, for the
    /// `headers` search column.
    pub headers: String,
    /// Links and codes.
    pub extracted: Extracted,
}

/// A parsed message. Borrows the raw bytes and decodes bodies on demand.
pub struct Mail<'a> {
    message: mail_parser::Message<'a>,
    root: Node,
    text: Option<Body>,
    html: Option<Body>,
    attachment_count: u32,
    parse_error: Option<ParseError>,
}

#[derive(Debug, Clone)]
struct Body {
    path: String,
    id: PartId,
}

#[derive(Debug)]
struct Node {
    path: String,
    id: PartId,
    kind: NodeKind,
    children: Vec<Node>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NodeKind {
    Multipart,
    /// A `message/rfc822` part. Its one child is the root of the embedded message.
    Message,
    Leaf,
}

impl<'a> Mail<'a> {
    /// Parses a message. This never fails: broken MIME is read as far as it goes and the
    /// first defect is kept as [`Mail::parse_error`].
    pub fn parse(raw: &'a [u8]) -> Self {
        let parser = MessageParser::new();
        let message = parser.parse(raw).unwrap_or_else(|| {
            // No header and no blank line: the whole input is the body of one text part.
            parser
                .parse_owned([b"\r\n", raw].concat())
                .unwrap_or_default()
        });
        let root = Node::message_root(message.root().root_part(), "");
        let mut mail = Self {
            message,
            root,
            text: None,
            html: None,
            attachment_count: 0,
            parse_error: None,
        };
        let mut found = Found::default();
        found.visit(&mail, &mail.root, true);
        mail.text = found.text;
        mail.html = found.html;
        mail.attachment_count = found.attachment_count;
        mail.parse_error = found.parse_error;
        mail
    }

    pub fn parse_error(&self) -> Option<ParseError> {
        self.parse_error
    }

    /// The part id of the text body: the first `text/plain` leaf in tree order that has no
    /// `attachment` disposition and no file name, outside embedded messages.
    pub fn text_part(&self) -> Option<&str> {
        self.text.as_ref().map(|body| body.path.as_str())
    }

    /// The part id of the HTML body, picked like the text body.
    pub fn html_part(&self) -> Option<&str> {
        self.html.as_ref().map(|body| body.path.as_str())
    }

    /// The text body, decoded with its charset.
    pub fn text(&self) -> Option<Cow<'_, str>> {
        self.body(self.text.as_ref())
    }

    /// The HTML body as sent, decoded with its charset.
    pub fn html(&self) -> Option<Cow<'_, str>> {
        self.body(self.html.as_ref())
    }

    /// The headers of the message in order, values unfolded with encoded words decoded.
    pub fn headers(&self) -> impl Iterator<Item = (&str, String)> {
        let headers: Headers<'_> = self.message.root().headers();
        headers.iter().map(|header| {
            let parsed = header.parse_as(HeaderForm::Text);
            let value = parsed.value().as_text().unwrap_or_default().to_owned();
            (header.raw_name(), value)
        })
    }

    /// The parts tree, root first, and every attachment in tree order. Decodes and hashes
    /// each part, so it is for reading one message, not for ingest.
    pub fn structure(&self) -> (Part, Vec<Attachment>) {
        let mut attachments = Vec::new();
        let parts = self.describe(&self.root, true, &mut attachments);
        (parts, attachments)
    }

    /// The decoded body of the part with this id. `None` for an unknown id and for a
    /// multipart, which has no body of its own.
    pub fn part_body(&self, path: &str) -> Option<PartBody<'_>> {
        let node = self.root.find(path)?;
        if node.kind == NodeKind::Multipart {
            return None;
        }
        let part = self.part(node.id);
        Some(PartBody {
            content_type: media_type(part),
            charset: charset(part),
            filename: filename(part),
            bytes: decoded(part),
        })
    }

    /// What ingest stores. `rcpt_to` are the envelope recipients, empty without an SMTP
    /// session.
    pub fn ingest(&self, rcpt_to: &[String]) -> Ingest {
        let root = self.message.root();
        let headers = root.headers();
        let to = addresses(headers.all_to());
        let cc = addresses(headers.all_cc());
        let mut bcc = addresses(headers.all_bcc());
        for rcpt in rcpt_to {
            let known = [&to, &cc, &bcc]
                .into_iter()
                .flatten()
                .any(|known| known.address.eq_ignore_ascii_case(rcpt));
            if !known {
                bcc.push(Address {
                    name: None,
                    address: rcpt.clone(),
                });
            }
        }

        let text = self.text().unwrap_or_default();
        let lines = text_lines(&text);
        let html = self.html();
        let html_text = html.as_deref().map(html_lines).unwrap_or_default();
        let snippet = snippet(
            if lines.is_empty() { &html_text } else { &lines },
            SNIPPET_CHARS,
        );

        let mut header_lines = String::new();
        let mut header_tags = Vec::new();
        let mut x_inbox = None;
        let mut unsubscribe = Vec::new();
        for (name, value) in self.headers() {
            if name.eq_ignore_ascii_case("x-tags") {
                header_tags.extend(value.split(',').filter_map(normalize_tag));
            } else if name.eq_ignore_ascii_case("x-inbox") && x_inbox.is_none() {
                x_inbox = InboxName::normalize(&value);
            } else if name.eq_ignore_ascii_case("list-unsubscribe") {
                unsubscribe.push(value.clone());
            }
            if !is_trace_header(name) {
                let _ = writeln!(header_lines, "{name}: {value}");
            }
        }

        let subject = headers.subject().unwrap_or_default().trim().to_owned();
        let extracted = extract(
            &subject,
            &lines,
            &html_text,
            html.as_deref(),
            unsubscribe.iter().map(String::as_str),
        );
        Ingest {
            date: headers
                .date()
                .filter(|date| date.is_valid())
                .map(|date| Timestamp::from_millis(date.to_timestamp().saturating_mul(1000))),
            message_id: headers
                .message_id()
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_owned),
            from: addresses(headers.all_from()).into_iter().next(),
            plus_tags: [&to, &cc, &bcc]
                .into_iter()
                .flatten()
                .flat_map(|recipient| plus_tags(&recipient.address))
                .collect(),
            to,
            cc,
            bcc,
            reply_to: addresses(headers.reply_to().into_iter()),
            subject,
            snippet,
            attachment_count: self.attachment_count,
            has_html: self.html.is_some(),
            parse_error: self.parse_error,
            x_inbox,
            header_tags,
            text: text.into_owned(),
            html_text,
            headers: header_lines,
            extracted,
        }
    }

    fn part(&self, id: PartId) -> MessagePart<'_> {
        self.message
            .part(id)
            .expect("node ids come from this message")
    }

    fn body(&self, body: Option<&Body>) -> Option<Cow<'_, str>> {
        let part = self.part(body?.id);
        Some(decode::text(decoded(part), charset(part).as_deref()))
    }

    fn is_body(&self, id: PartId) -> bool {
        [&self.text, &self.html]
            .into_iter()
            .flatten()
            .any(|body| body.id == id)
    }

    fn describe(&self, node: &Node, outer: bool, attachments: &mut Vec<Attachment>) -> Part {
        let part = self.part(node.id);
        let disposition = disposition(part);
        let mut described = Part {
            part: node.path.clone(),
            content_type: media_type(part),
            charset: charset(part),
            disposition,
            filename: filename(part),
            content_id: part.content_id().map(str::to_owned),
            size: 0,
            sha256: None,
            children: Vec::new(),
        };
        // Reserve the slot first, so attachments stay in tree order.
        let slot =
            (outer && node.kind != NodeKind::Multipart && !self.is_body(node.id)).then(|| {
                attachments.push(Attachment {
                    part: described.part.clone(),
                    filename: described.filename.clone(),
                    content_type: described.content_type.clone(),
                    inline: described.content_id.is_some()
                        && disposition != Some(Disposition::Attachment),
                    content_id: described.content_id.clone(),
                    size: 0,
                    sha256: String::new(),
                });
                attachments.len() - 1
            });
        described.children = node
            .children
            .iter()
            .map(|child| self.describe(child, outer && node.kind != NodeKind::Message, attachments))
            .collect();
        if node.kind == NodeKind::Multipart {
            described.size = described.children.iter().map(|child| child.size).sum();
        } else {
            let bytes = decoded(part);
            described.size = bytes.len() as u32;
            described.sha256 = Some(hex(&Sha256::digest(&bytes)));
        }
        if let Some(slot) = slot {
            attachments[slot].size = described.size;
            attachments[slot].sha256 = described.sha256.clone().unwrap_or_default();
        }
        described
    }
}

impl Node {
    fn find(&self, path: &str) -> Option<&Node> {
        if self.path == path {
            return Some(self);
        }
        self.children.iter().find_map(|child| child.find(path))
    }

    /// The root part of a message. `prefix` is empty for the outer message and `2.` for the
    /// message embedded in part `2`. A multipart root is `0` and its children count from 1;
    /// a single-part message is `1`.
    fn message_root(part: MessagePart<'_>, prefix: &str) -> Self {
        if part.is_multipart() {
            Self::new(part, format!("{prefix}0"), prefix)
        } else {
            Self::new(part, format!("{prefix}1"), &format!("{prefix}1."))
        }
    }

    fn new(part: MessagePart<'_>, path: String, child_prefix: &str) -> Self {
        let (kind, children) = match part.kind() {
            PartKind::Multipart => {
                let children = part
                    .children()
                    .enumerate()
                    .map(|(index, child)| {
                        let path = format!("{child_prefix}{}", index + 1);
                        let prefix = format!("{path}.");
                        Self::new(child, path, &prefix)
                    })
                    .collect();
                (NodeKind::Multipart, children)
            }
            PartKind::Message(embedded) => {
                let child = Self::message_root(embedded.root_part(), &format!("{path}."));
                (NodeKind::Message, vec![child])
            }
            _ => (NodeKind::Leaf, Vec::new()),
        };
        Self {
            path,
            id: part.id(),
            kind,
            children,
        }
    }
}

/// What one depth-first pass over the tree finds: the bodies, the attachment count and the
/// first defect.
#[derive(Default)]
struct Found {
    text: Option<Body>,
    html: Option<Body>,
    attachment_count: u32,
    parse_error: Option<ParseError>,
}

impl Found {
    fn visit(&mut self, mail: &Mail<'_>, node: &Node, outer: bool) {
        let part = mail.part(node.id);
        match node.kind {
            NodeKind::Multipart => {
                for child in &node.children {
                    self.visit(mail, child, outer);
                }
                if part.flags().contains(PartFlags::UNTERMINATED) {
                    self.defect(ParseError::UnterminatedMultipart);
                }
            }
            NodeKind::Message => {
                self.leaf(part, node, outer, false);
                for child in &node.children {
                    self.visit(mail, child, false);
                }
            }
            NodeKind::Leaf => self.leaf(part, node, outer, true),
        }
    }

    fn leaf(&mut self, part: MessagePart<'_>, node: &Node, outer: bool, can_be_body: bool) {
        if lacks_boundary(part) {
            self.defect(ParseError::MissingBoundary);
        }
        let mut is_body = false;
        if outer && can_be_body {
            let unnamed = disposition(part) != Some(Disposition::Attachment)
                && part.attachment_name().is_none();
            let slot = match media_type(part).as_str() {
                "text/plain" if unnamed => Some(&mut self.text),
                "text/html" if unnamed => Some(&mut self.html),
                _ => None,
            };
            if let Some(slot @ None) = slot {
                *slot = Some(Body {
                    path: node.path.clone(),
                    id: node.id,
                });
                is_body = true;
            }
        }
        if is_body && charset(part).is_some_and(|label| decode::charset(&label).is_none()) {
            self.defect(ParseError::UnknownCharset);
        }
        if part.encoding() == Encoding::Base64 && !Base64::scan(raw_body(part)).valid {
            self.defect(ParseError::InvalidBase64);
        }
        if outer && !is_body {
            let inline =
                part.content_id().is_some() && disposition(part) != Some(Disposition::Attachment);
            self.attachment_count += u32::from(!inline);
        }
    }

    fn defect(&mut self, error: ParseError) {
        self.parse_error.get_or_insert(error);
    }
}

/// A `multipart/*` part that could not be split because it names no boundary.
fn lacks_boundary(part: MessagePart<'_>) -> bool {
    !part.is_multipart()
        && part.content_type().is_some_and(|content_type| {
            content_type.ctype().eq_ignore_ascii_case("multipart")
                && !content_type.has_attribute("boundary")
        })
}

fn media_type(part: MessagePart<'_>) -> String {
    match part.content_type() {
        Some(_) if lacks_boundary(part) => "text/plain".to_owned(),
        Some(content_type) => match content_type.subtype() {
            Some(subtype) => format!("{}/{subtype}", content_type.ctype()).to_ascii_lowercase(),
            None => content_type.ctype().to_ascii_lowercase(),
        },
        None => "text/plain".to_owned(),
    }
}

fn charset(part: MessagePart<'_>) -> Option<String> {
    if lacks_boundary(part) {
        return None;
    }
    let label = part.content_type()?.attribute("charset")?;
    Some(label.to_ascii_lowercase())
}

fn disposition(part: MessagePart<'_>) -> Option<Disposition> {
    let disposition = part.content_disposition()?;
    if disposition.is_attachment() {
        Some(Disposition::Attachment)
    } else if disposition.is_inline() {
        Some(Disposition::Inline)
    } else {
        None
    }
}

/// The `Content-Disposition` file name, an extended `filename*` winning over a plain
/// `filename`, else the `Content-Type` `name`.
fn filename(part: MessagePart<'_>) -> Option<String> {
    part.headers()
        .get(HeaderName::ContentDisposition)
        .and_then(|header| extended_filename(header.raw_value()))
        .or_else(|| part.attachment_name().map(str::to_owned))
}

/// The body as written. `mail-parser` leaves out the line break before a delimiter. A last
/// child that runs to the end of the input, because its multipart was never closed, loses
/// its final line break the same way.
fn raw_body<'m>(part: MessagePart<'m>) -> &'m [u8] {
    let body = part.raw_body();
    let at_end = part.offset_end() as usize == part.message().source_bytes().len();
    if !(at_end && part.flags().contains(PartFlags::MISSING_DELIMITER)) {
        return body;
    }
    body.strip_suffix(b"\r\n")
        .or_else(|| body.strip_suffix(b"\n"))
        .unwrap_or(body)
}

/// The body of a part after its transfer encoding, before any charset conversion.
fn decoded(part: MessagePart<'_>) -> Cow<'_, [u8]> {
    match part.encoding() {
        Encoding::Base64 => Cow::Owned(Base64::decode(raw_body(part)).0),
        encoding => encoding.decode(raw_body(part)),
    }
}

/// Headers relays and filters add on the way. They make up most of a real message's header
/// block, nobody searches them, and leaving them out keeps the index small. The Headers tab
/// still shows them.
fn is_trace_header(name: &str) -> bool {
    const TRACE: [&str; 5] = [
        "received",
        "x-received",
        "dkim-signature",
        "authentication-results",
        "x-google-dkim-signature",
    ];
    TRACE.iter().any(|trace| name.eq_ignore_ascii_case(trace))
        || name
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("arc-"))
}

/// Every mailbox of the given headers that has an address, groups flattened.
fn addresses<'m>(lists: impl Iterator<Item = AddressList<'m>>) -> Vec<Address> {
    lists
        .flat_map(|list| list.mailboxes())
        .filter_map(|mailbox| {
            Some(Address {
                name: mailbox
                    .name()
                    .filter(|name| !name.is_empty())
                    .map(str::to_owned),
                address: mailbox.address()?.to_owned(),
            })
        })
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    })
}
