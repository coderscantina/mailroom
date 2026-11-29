//! Generated mail for capacity tests and demo seeding. A [`Generator`] makes messages of a
//! wanted size in three shapes, the mix the targets in the technical briefing name: HTML
//! with a text alternative, the same with a binary attachment, and plain text.
//!
//! The text is drawn from a made-up vocabulary whose word frequencies follow Zipf's law, as
//! the words of real text do: the 100 most common words make up about 38% of the text and
//! the 10,000 most common about 75%. A full-text index over it has common and rare words
//! like one over real mail. Everything comes from one seed, so a run can be repeated.

use std::fmt::Write as _;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;

/// Words in the vocabulary.
const VOCABULARY: usize = 200_000;

const SYLLABLES: [&str; 32] = [
    "ka", "to", "mi", "ra", "ne", "so", "lu", "vi", "da", "po", "ge", "fi", "bo", "ta", "re", "nu",
    "sha", "len", "mor", "tin", "val", "ker", "dos", "pim", "gra", "sol", "ven", "tur", "bel",
    "nor", "kes", "zan",
];

const SUBJECTS: [&str; 8] = [
    "Reset your password",
    "Your order has shipped",
    "Verify your email address",
    "Your weekly summary",
    "Invoice for your subscription",
    "Welcome aboard",
    "Your sign-in code",
    "A new device signed in",
];

/// What a generated message is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// `multipart/alternative` with a text and an HTML body.
    Html,
    /// `multipart/mixed`: text and HTML bodies and a base64 attachment of random bytes, which
    /// compresses as badly as a real PDF or image.
    Attachment,
    /// One `text/plain` body.
    Text,
}

/// One generated message with its SMTP envelope.
#[derive(Debug, Clone)]
pub struct Message {
    pub mail_from: String,
    pub rcpt_to: String,
    /// The message with CRLF line breaks, ready for DATA.
    pub raw: Vec<u8>,
}

/// Makes messages. Two generators with the same seed make the same messages.
#[derive(Debug)]
pub struct Generator {
    rng: fastrand::Rng,
    sequence: u64,
}

impl Generator {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: fastrand::Rng::with_seed(seed),
            sequence: 0,
        }
    }

    /// A message of about `size` bytes in a shape drawn from the mix: six in ten HTML, three
    /// in ten with an attachment, one in ten plain text. `app` names the sending app, which
    /// shows in the addresses and the `Message-ID`.
    pub fn message(&mut self, app: &str, size: usize) -> Message {
        let shape = self.pick([6, 3, 1]);
        self.message_of(shape, app, size)
    }

    /// Draws a shape with the given weights for HTML, attachment and text.
    pub fn pick(&mut self, [html, attachment, text]: [u32; 3]) -> Shape {
        let draw = self.rng.u32(0..html + attachment + text);
        if draw < html {
            Shape::Html
        } else if draw < html + attachment {
            Shape::Attachment
        } else {
            Shape::Text
        }
    }

    /// A message of about `size` bytes in the given shape. It is never shorter than its
    /// headers and one sentence.
    pub fn message_of(&mut self, shape: Shape, app: &str, size: usize) -> Message {
        self.sequence += 1;
        let sequence = self.sequence;
        let subject = SUBJECTS[self.rng.usize(0..SUBJECTS.len())];
        let user = format!("user{}@example.test", self.rng.u32(0..5000));
        let mail_from = format!("noreply@{app}.example");
        let mut raw = String::with_capacity(size + 1024);
        let _ = write!(
            raw,
            "From: {app} <{mail_from}>\r\nTo: {user}\r\nSubject: {subject} #{sequence}\r\n\
             Message-ID: <{sequence}.{:016x}@{app}.example>\r\nX-Mailer: mailroom-workload\r\n\
             MIME-Version: 1.0\r\n",
            self.rng.u64(..),
        );
        // One message in eight carries a tag.
        if sequence.is_multiple_of(8) {
            raw.push_str("X-Tags: checkout\r\n");
        }
        let boundary = format!("part-{sequence}");
        let body = size.saturating_sub(raw.len());
        match shape {
            Shape::Text => {
                raw.push_str("Content-Type: text/plain; charset=utf-8\r\n\r\n");
                self.text(&mut raw, body);
            }
            Shape::Html => {
                let _ = write!(
                    raw,
                    "Content-Type: multipart/alternative; boundary=\"{boundary}\"\r\n\r\n"
                );
                self.alternatives(&mut raw, &boundary, body);
                let _ = write!(raw, "--{boundary}--\r\n");
            }
            Shape::Attachment => {
                let _ = write!(
                    raw,
                    "Content-Type: multipart/mixed; boundary=\"{boundary}\"\r\n\r\n"
                );
                // The bodies take a fifth, the attachment the rest.
                self.alternatives(&mut raw, &boundary, body / 5);
                let _ = write!(
                    raw,
                    "--{boundary}\r\nContent-Type: application/pdf; name=\"document-{sequence}.pdf\"\r\n\
                     Content-Disposition: attachment; filename=\"document-{sequence}.pdf\"\r\n\
                     Content-Transfer-Encoding: base64\r\n\r\n"
                );
                let left = size.saturating_sub(raw.len() + boundary.len() + 8);
                let mut bytes = vec![0u8; left / 78 * 57];
                self.rng.fill(&mut bytes);
                for line in bytes.chunks(57) {
                    raw.push_str(&BASE64.encode(line));
                    raw.push_str("\r\n");
                }
                let _ = write!(raw, "--{boundary}--\r\n");
            }
        }
        Message {
            mail_from,
            rcpt_to: user,
            raw: raw.into_bytes(),
        }
    }

    /// A text part of a tenth of `size` and an HTML part of the rest, as two parts of the
    /// multipart `boundary` belongs to.
    fn alternatives(&mut self, raw: &mut String, boundary: &str, size: usize) {
        let _ = write!(
            raw,
            "--{boundary}\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n"
        );
        self.text(raw, size / 10);
        let _ = write!(
            raw,
            "--{boundary}\r\nContent-Type: text/html; charset=utf-8\r\n\r\n"
        );
        self.html(raw, size - size / 10);
    }

    /// Lines of words, `size` bytes in all, with one link.
    fn text(&mut self, raw: &mut String, size: usize) {
        let end = raw.len() + size;
        let _ = write!(
            raw,
            "Open https://app.example/t/{:016x} to go on.\r\n",
            self.rng.u64(..)
        );
        while raw.len() < end {
            let line_end = (raw.len() + 72).min(end);
            while raw.len() < line_end {
                self.word(raw);
                raw.push(' ');
            }
            raw.push_str("\r\n");
        }
    }

    /// An HTML body of `size` bytes, laid out as mail is: nested tables, inline styles, an
    /// image and a link per block. About an eighth of it is text, the upper end of what
    /// transactional mail and newsletters carry.
    fn html(&mut self, raw: &mut String, size: usize) {
        let end = raw.len() + size;
        raw.push_str(
            "<!DOCTYPE html>\r\n<html><head><meta charset=\"utf-8\">\r\n\
             <style>body{margin:0;font-family:Helvetica,Arial,sans-serif}</style></head><body>\r\n\
             <table width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" role=\"presentation\">\r\n",
        );
        let _ = write!(
            raw,
            "<tr><td><a href=\"https://app.example/t/{:016x}\">Open the app</a></td></tr>\r\n",
            self.rng.u64(..)
        );
        while raw.len() + 32 < end {
            let _ = write!(
                raw,
                "<tr><td align=\"left\" valign=\"top\" style=\"padding:12px 24px;\
                 font-family:Helvetica,Arial,sans-serif;font-size:14px;line-height:20px;\
                 color:#333333;border-bottom:1px solid #eeeeee\">\r\n\
                 <table width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\" \
                 role=\"presentation\"><tr>\r\n\
                 <td width=\"48\" valign=\"top\" style=\"padding-right:12px\">\
                 <img src=\"https://cdn.app.example/i/{:016x}.png\" width=\"48\" height=\"48\" \
                 alt=\"\" style=\"display:block;border:0\"></td>\r\n\
                 <td valign=\"top\" style=\"font-family:Helvetica,Arial,sans-serif;\
                 font-size:14px;line-height:20px;color:#333333\">\
                 <p style=\"margin:0 0 8px 0\">",
                self.rng.u64(..)
            );
            for _ in 0..self.rng.usize(8..20) {
                self.word(raw);
                raw.push(' ');
            }
            let _ = write!(
                raw,
                "</p>\r\n<a href=\"https://app.example/l/{:016x}\" \
                 style=\"color:#1a73e8;text-decoration:underline\">",
                self.rng.u64(..)
            );
            self.word(raw);
            raw.push_str("</a></td>\r\n</tr></table>\r\n</td></tr>\r\n");
        }
        raw.push_str("</table></body></html>\r\n");
    }

    /// One word of the vocabulary. Word number n comes up about 1/n as often as the first
    /// one, and the number spells the word, one syllable for every five bits.
    fn word(&mut self, raw: &mut String) {
        // A rank spread evenly on a log scale has a frequency of 1 over the rank.
        let rank = (VOCABULARY as f64).powf(self.rng.f64());
        let mut number = rank as usize - 1;
        loop {
            raw.push_str(SYLLABLES[number % SYLLABLES.len()]);
            number /= SYLLABLES.len();
            if number == 0 {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_have_the_wanted_size_and_repeat_with_the_seed() {
        for shape in [Shape::Html, Shape::Attachment, Shape::Text] {
            let message = Generator::new(7).message_of(shape, "shop", 50_000);
            let off = message.raw.len().abs_diff(50_000);
            assert!(off < 500, "{shape:?} is {} bytes", message.raw.len());
            assert_eq!(
                message.raw,
                Generator::new(7).message_of(shape, "shop", 50_000).raw
            );
            // Every line break is CRLF and no line is longer than SMTP allows.
            let text = String::from_utf8(message.raw).unwrap();
            assert!(
                text.split("\r\n")
                    .all(|line| !line.contains('\n') && line.len() <= 998)
            );
            assert_eq!(message.mail_from, "noreply@shop.example");
        }
        let mut generator = Generator::new(7);
        let first = generator.message("shop", 2000);
        assert_ne!(first.raw, generator.message("shop", 2000).raw);
    }
}
