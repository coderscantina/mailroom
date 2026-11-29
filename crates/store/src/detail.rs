//! Reads of one message: the detail, one decoded part and the viewer's HTML. Everything past
//! the summary is cut from the raw message on read (mail model, "Stored message").

use mailroom_api::{Attachment, Disposition, Envelope, Header, Id, InboxName, MessageDetail, Part};
use mailroom_mail::Mail;
use sqlx::{AssertSqlSafe, Row as _};

use crate::extract::from_json;
use crate::query::{SUMMARY_COLUMNS, id, summary};
use crate::{Result, Store, StoreError};

/// One decoded part, after its transfer encoding. Text keeps its declared charset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartContent {
    /// Lowercase `type/subtype`.
    pub content_type: String,
    pub charset: Option<String>,
    pub filename: Option<String>,
    pub bytes: Vec<u8>,
}

impl Store {
    /// The newest message, in `inbox` when given. `None` when there is none.
    pub async fn latest(&self, inbox: Option<&InboxName>) -> Result<Option<Id>> {
        let newest: Option<Vec<u8>> = match inbox {
            Some(inbox) => {
                sqlx::query_scalar(
                    "SELECT id FROM messages WHERE inbox_id = \
                     (SELECT id FROM inboxes WHERE name = ?) ORDER BY rowid DESC LIMIT 1",
                )
                .bind(inbox.as_str())
                .fetch_optional(&self.inner.read)
                .await?
            }
            None => {
                sqlx::query_scalar("SELECT id FROM messages ORDER BY rowid DESC LIMIT 1")
                    .fetch_optional(&self.inner.read)
                    .await?
            }
        };
        newest.as_deref().map(id).transpose()
    }

    /// One message with its bodies, headers, parts and envelope. `None` for an unknown id.
    pub async fn detail(&self, message: Id) -> Result<Option<MessageDetail>> {
        let sql = format!(
            "SELECT {SUMMARY_COLUMNS}, t.mail_from, t.rcpt_to, t.smtp_username, t.client_addr, \
             t.helo, t.parse_error, e.links, e.codes FROM messages m \
             JOIN message_text t ON t.message = m.rowid \
             LEFT JOIN message_extract e ON e.message = m.rowid WHERE m.id = ?"
        );
        let row = sqlx::query(AssertSqlSafe(sql))
            .bind(&message.as_ulid().to_bytes()[..])
            .fetch_optional(&self.inner.read)
            .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let summary = summary(&row)?;
        let rcpt_to: String = row.try_get("rcpt_to")?;
        let envelope = Envelope {
            mail_from: row.try_get("mail_from")?,
            rcpt_to: serde_json::from_str(&rcpt_to).map_err(StoreError::database)?,
        };
        let (smtp_username, client_addr, helo, parse_error) = (
            row.try_get("smtp_username")?,
            row.try_get("client_addr")?,
            row.try_get("helo")?,
            row.try_get("parse_error")?,
        );
        let links: Option<&str> = row.try_get("links")?;
        let codes: Option<&str> = row.try_get("codes")?;
        let links = links.map(from_json).transpose()?.unwrap_or_default();
        let codes = codes.map(from_json).transpose()?.unwrap_or_default();
        let Some(raw) = self.raw(message).await? else {
            return Ok(None);
        };
        let releases = crate::writer::releases(&self.inner.read, message).await?;
        let read = blocking(move || {
            let mail = Mail::parse(&raw);
            let (root, attachments) = mail.structure();
            let headers = mail
                .headers()
                .map(|(name, value)| Header {
                    name: name.to_owned(),
                    value,
                })
                .collect();
            (
                mail.text().map(|text| text.into_owned()),
                mail.html().map(|html| html.into_owned()),
                headers,
                part(root),
                attachments.into_iter().map(attachment).collect(),
            )
        })
        .await?;
        let (text, html, headers, root, attachments) = read;
        Ok(Some(MessageDetail {
            summary,
            text,
            html,
            headers,
            parts: vec![root],
            attachments,
            envelope,
            smtp_username,
            client_addr,
            helo,
            links,
            codes,
            releases,
            parse_error,
        }))
    }

    /// One part's decoded body. `None` for an unknown message or part, and for a multipart.
    pub async fn part(&self, message: Id, path: &str) -> Result<Option<PartContent>> {
        let Some(raw) = self.raw(message).await? else {
            return Ok(None);
        };
        let path = path.to_owned();
        blocking(move || {
            let mail = Mail::parse(&raw);
            mail.part_body(&path).map(|body| PartContent {
                content_type: body.content_type,
                charset: body.charset,
                filename: body.filename,
                bytes: body.bytes.into_owned(),
            })
        })
        .await
    }

    /// The HTML body for the sandboxed viewer: `cid:` images inlined and links opening in
    /// a new tab. `None` for an unknown message and for one without an HTML body.
    pub async fn html(&self, message: Id) -> Result<Option<String>> {
        let Some(raw) = self.raw(message).await? else {
            return Ok(None);
        };
        blocking(move || crate::html::viewer_html(&Mail::parse(&raw))).await
    }
}

/// Parsing and hashing a large message takes a while, so it runs on the blocking pool.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(StoreError::database)
}

fn part(part: mailroom_mail::Part) -> Part {
    Part {
        part: part.part,
        content_type: part.content_type,
        charset: part.charset,
        disposition: part.disposition.map(|disposition| match disposition {
            mailroom_mail::Disposition::Inline => Disposition::Inline,
            mailroom_mail::Disposition::Attachment => Disposition::Attachment,
        }),
        filename: part.filename,
        content_id: part.content_id,
        size: part.size,
        sha256: part.sha256,
        children: part.children.into_iter().map(self::part).collect(),
    }
}

fn attachment(attachment: mailroom_mail::Attachment) -> Attachment {
    Attachment {
        part: attachment.part,
        filename: attachment.filename,
        content_type: attachment.content_type,
        content_id: attachment.content_id,
        inline: attachment.inline,
        size: attachment.size,
        sha256: attachment.sha256,
    }
}
