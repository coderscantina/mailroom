//! Buffered line and DATA reading on one connection. Replies are collected and written
//! before the next read that has to wait, so pipelined commands get their answers in one
//! segment.

use std::io;
use std::time::Duration;

use memchr::{memchr, memmem};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Longest command line, in bytes. RFC 5321 asks for 512. AUTH responses and SMTPUTF8
/// addresses need more room.
const MAX_LINE: usize = 4096;

/// The end of DATA: a line with only a dot.
const END_OF_DATA: &[u8] = b"\r\n.\r\n";

pub(crate) struct Connection<S> {
    stream: S,
    /// Bytes read from the client and not consumed yet.
    input: Vec<u8>,
    /// Replies not written yet.
    output: Vec<u8>,
    idle_timeout: Duration,
}

pub(crate) enum Line {
    /// A command line without its line break.
    Text(String),
    /// The client closed the connection.
    Closed,
    TooLong,
    /// Nothing arrived within the idle timeout.
    Idle,
}

pub(crate) enum Data {
    /// The message with dot-stuffing removed, ending in its last line break.
    Message(Vec<u8>),
    /// The message went over the limit. It was read to its end and dropped.
    TooLarge,
    Closed,
    Idle,
}

impl<S: AsyncRead + AsyncWrite + Unpin> Connection<S> {
    pub fn new(stream: S, idle_timeout: Duration) -> Self {
        Self {
            stream,
            input: Vec::new(),
            output: Vec::new(),
            idle_timeout,
        }
    }

    /// Queues one reply line.
    pub fn reply(&mut self, line: &str) {
        self.output.extend_from_slice(line.as_bytes());
        self.output.extend_from_slice(b"\r\n");
    }

    /// Writes the queued replies. A client that does not read them for the idle timeout
    /// fails the session.
    pub async fn flush(&mut self) -> io::Result<()> {
        Self::write(&mut self.stream, &mut self.output, self.idle_timeout).await
    }

    /// The next command line. Ends at LF, with or without a CR before it.
    pub async fn read_line(&mut self) -> io::Result<Line> {
        loop {
            if let Some(end) = memchr(b'\n', &self.input) {
                let line = self.input[..end]
                    .strip_suffix(b"\r")
                    .unwrap_or(&self.input[..end]);
                let line = String::from_utf8_lossy(line).into_owned();
                self.input.drain(..=end);
                return Ok(Line::Text(line));
            }
            if self.input.len() > MAX_LINE {
                return Ok(Line::TooLong);
            }
            match Self::fill(
                &mut self.stream,
                &mut self.output,
                &mut self.input,
                self.idle_timeout,
            )
            .await?
            {
                Fill::Read => {}
                Fill::Closed => return Ok(Line::Closed),
                Fill::Idle => return Ok(Line::Idle),
            }
        }
    }

    /// Reads a message up to the line with only a dot. `max` is the size limit and
    /// `size_hint` what the client announced, to size the buffer once.
    pub async fn read_data(&mut self, max: usize, size_hint: usize) -> io::Result<Data> {
        // The message starts at a line start. A leading line break stands in for the one
        // before DATA, so a dot on the first line is found like any other.
        let mut body = Vec::with_capacity(size_hint.min(max) + self.input.len() + 2);
        body.extend_from_slice(b"\r\n");
        body.append(&mut self.input);
        let mut searched = 0;
        let mut too_large = false;
        let end = loop {
            if let Some(found) = memmem::find(&body[searched..], END_OF_DATA) {
                break searched + found;
            }
            // The end marker may be cut by the read boundary.
            searched = body.len().saturating_sub(END_OF_DATA.len() - 1);
            if body.len().saturating_sub(2) > max {
                // Over the limit: keep reading to the end marker, but keep nothing.
                too_large = true;
                body.drain(..searched);
                searched = 0;
            }
            match Self::fill(
                &mut self.stream,
                &mut self.output,
                &mut body,
                self.idle_timeout,
            )
            .await?
            {
                Fill::Read => {}
                Fill::Closed => return Ok(Data::Closed),
                Fill::Idle => return Ok(Data::Idle),
            }
        };
        // What follows the end marker belongs to the next command.
        self.input
            .extend_from_slice(&body[end + END_OF_DATA.len()..]);
        if too_large {
            return Ok(Data::TooLarge);
        }
        body.truncate(end + 2);
        unstuff(&mut body);
        if body.len() > max {
            return Ok(Data::TooLarge);
        }
        Ok(Data::Message(body))
    }

    /// Writes the pending replies, then waits for more input and appends it to `into`.
    async fn fill(
        stream: &mut S,
        output: &mut Vec<u8>,
        into: &mut Vec<u8>,
        idle_timeout: Duration,
    ) -> io::Result<Fill> {
        Self::write(stream, output, idle_timeout).await?;
        into.reserve(8 * 1024);
        match tokio::time::timeout(idle_timeout, stream.read_buf(into)).await {
            Ok(Ok(0)) => Ok(Fill::Closed),
            Ok(Ok(_)) => Ok(Fill::Read),
            Ok(Err(error)) => Err(error),
            Err(_) => Ok(Fill::Idle),
        }
    }
}

impl<S: AsyncRead + AsyncWrite + Unpin> Connection<S> {
    async fn write(stream: &mut S, output: &mut Vec<u8>, idle_timeout: Duration) -> io::Result<()> {
        if output.is_empty() {
            return Ok(());
        }
        let written = tokio::time::timeout(idle_timeout, async {
            stream.write_all(output).await?;
            stream.flush().await
        })
        .await;
        output.clear();
        written.unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))
    }
}

enum Fill {
    Read,
    Closed,
    Idle,
}

/// Removes the leading line break [`Connection::read_data`] adds and the first dot of every
/// line that starts with one, in place.
fn unstuff(body: &mut Vec<u8>) {
    let stuffed = memmem::Finder::new(b"\r\n.");
    let mut written = 0;
    let mut pending = 2;
    let mut search = 0;
    while let Some(found) = stuffed.find(&body[search..]) {
        let dot = search + found + 2;
        body.copy_within(pending..dot, written);
        written += dot - pending;
        pending = dot + 1;
        search = dot + 1;
    }
    body.copy_within(pending.., written);
    body.truncate(written + body.len() - pending);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unstuffed(wire: &str) -> String {
        let mut body = format!("\r\n{wire}").into_bytes();
        unstuff(&mut body);
        String::from_utf8(body).unwrap()
    }

    #[test]
    fn leading_dots_are_removed_once_per_line() {
        assert_eq!(unstuffed("plain\r\n"), "plain\r\n");
        assert_eq!(
            unstuffed("..first\r\na.b\r\n..\r\n...x\r\n"),
            ".first\r\na.b\r\n.\r\n..x\r\n"
        );
        assert_eq!(unstuffed(""), "");
    }
}
