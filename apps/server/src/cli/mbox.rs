//! mbox in the mboxrd form: each message starts with a `From ` line, body lines that match
//! `>*From ` get one more `>`, and a blank line follows each message. Reading undoes both,
//! so a message that ends in a line break comes back byte for byte.

use mailroom_api::Timestamp;

/// Appends one message to `out`. `sender` is the envelope sender, or `MAILER-DAEMON`.
pub fn write(out: &mut Vec<u8>, sender: &str, received_at: Timestamp, raw: &[u8]) {
    let sender = match sender.trim() {
        "" => "MAILER-DAEMON",
        sender if sender.contains(char::is_whitespace) => "MAILER-DAEMON",
        sender => sender,
    };
    let date = received_at.as_jiff().strftime("%a %b %e %H:%M:%S %Y");
    out.extend_from_slice(format!("From {sender} {date}\n").as_bytes());
    for line in raw.split_inclusive(|&byte| byte == b'\n') {
        if is_from_line(unquoted(line)) {
            out.push(b'>');
        }
        out.extend_from_slice(line);
    }
    if !raw.ends_with(b"\n") {
        out.push(b'\n');
    }
    out.push(b'\n');
}

/// Whether `bytes` looks like an mbox: it starts with a `From ` line.
pub fn is_mbox(bytes: &[u8]) -> bool {
    is_from_line(bytes)
}

/// The messages of an mbox, in file order.
pub fn read(bytes: &[u8]) -> Vec<Vec<u8>> {
    let mut messages = Vec::new();
    let mut current: Option<Vec<u8>> = None;
    for line in bytes.split_inclusive(|&byte| byte == b'\n') {
        if is_from_line(line) {
            messages.extend(current.take().map(finish));
            current = Some(Vec::new());
            continue;
        }
        let Some(message) = current.as_mut() else {
            // Text before the first `From ` line belongs to no message.
            continue;
        };
        match line.first() == Some(&b'>') && is_from_line(unquoted(line)) {
            true => message.extend_from_slice(&line[1..]),
            false => message.extend_from_slice(line),
        }
    }
    messages.extend(current.map(finish));
    messages
}

/// Drops the blank line that separates a message from the next.
fn finish(mut message: Vec<u8>) -> Vec<u8> {
    if message.ends_with(b"\n") {
        message.pop();
    }
    message
}

fn is_from_line(line: &[u8]) -> bool {
    line.starts_with(b"From ")
}

/// The line without its leading `>`s.
fn unquoted(line: &[u8]) -> &[u8] {
    let quotes = line.iter().take_while(|&&byte| byte == b'>').count();
    &line[quotes..]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_survive_a_round_trip_byte_for_byte() {
        let at: Timestamp = "2026-11-29T14:30:00Z".parse().unwrap();
        let messages: [&[u8]; 3] = [
            b"Subject: one\r\n\r\nFrom the team\r\n>From quoted\r\n\r\n",
            b"Subject: two\n\nplain LF\n>>From deep\n",
            b"Subject: three\r\n\r\nlast\r\n",
        ];
        let mut mbox = Vec::new();
        for raw in messages {
            write(&mut mbox, "app@shop.test", at, raw);
        }
        let text = String::from_utf8_lossy(&mbox);
        assert!(text.starts_with("From app@shop.test Sun Nov 29 14:30:00 2026\n"));
        assert!(text.contains("\r\n>From the team\r\n>>From quoted"));
        assert!(is_mbox(&mbox));
        assert_eq!(read(&mbox), messages.map(<[u8]>::to_vec));
    }
}
