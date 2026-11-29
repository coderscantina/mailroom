//! Buffered line and DATA reading on one connection, in plain text or inside TLS. Replies
//! are collected and written before the next read that has to wait, so pipelined commands
//! get their answers in one segment.

use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use memchr::{memchr, memmem};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;

/// Longest command line, in bytes up to its LF. RFC 5321 asks for 512. AUTH responses and
/// SMTPUTF8 addresses need more room.
const MAX_LINE: usize = 4096;

/// The end of DATA: a line with only a dot.
const END_OF_DATA: &[u8] = b"\r\n.\r\n";

/// How long the goodbye of a closing connection may take.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(5);

/// The client's byte stream, before or after the TLS handshake.
enum Stream<S> {
    Plain(S),
    Tls(Box<TlsStream<S>>),
    /// A handshake is running or has failed.
    Gone,
}

impl<S: AsyncRead + AsyncWrite + Unpin> AsyncRead for Stream<S> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Plain(stream) => Pin::new(stream).poll_read(cx, buf),
            Self::Tls(stream) => Pin::new(stream).poll_read(cx, buf),
            Self::Gone => Poll::Ready(Err(io::ErrorKind::NotConnected.into())),
        }
    }
}

impl<S: AsyncRead + AsyncWrite + Unpin> AsyncWrite for Stream<S> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Self::Plain(stream) => Pin::new(stream).poll_write(cx, buf),
            Self::Tls(stream) => Pin::new(stream).poll_write(cx, buf),
            Self::Gone => Poll::Ready(Err(io::ErrorKind::NotConnected.into())),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Plain(stream) => Pin::new(stream).poll_flush(cx),
            Self::Tls(stream) => Pin::new(stream).poll_flush(cx),
            Self::Gone => Poll::Ready(Ok(())),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Plain(stream) => Pin::new(stream).poll_shutdown(cx),
            Self::Tls(stream) => Pin::new(stream).poll_shutdown(cx),
            Self::Gone => Poll::Ready(Ok(())),
        }
    }
}

pub(crate) struct Connection<S> {
    stream: Stream<S>,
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
            stream: Stream::Plain(stream),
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

    /// Writes the queued replies, then runs the TLS handshake. Everything read so far is
    /// dropped: what a client sends ahead of the handshake is not part of the encrypted
    /// session and must not run inside it (RFC 3207, section 4.2).
    pub async fn start_tls(&mut self, acceptor: &TlsAcceptor) -> io::Result<()> {
        self.flush().await?;
        self.input.clear();
        let Stream::Plain(plain) = std::mem::replace(&mut self.stream, Stream::Gone) else {
            return Err(io::Error::other("TLS is already active"));
        };
        let handshake = tokio::time::timeout(self.idle_timeout, acceptor.accept(plain)).await;
        let stream = handshake.unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))?;
        self.stream = Stream::Tls(Box::new(stream));
        Ok(())
    }

    /// Writes the queued replies and says goodbye: TLS sends its close notice.
    pub async fn close(&mut self) -> io::Result<()> {
        let flushed = self.flush().await;
        let _ = tokio::time::timeout(CLOSE_TIMEOUT, self.stream.shutdown()).await;
        flushed
    }

    /// The next command line. Ends at LF, with or without a CR before it.
    pub async fn read_line(&mut self) -> io::Result<Line> {
        loop {
            if let Some(end) = memchr(b'\n', &self.input) {
                // A whole line can arrive in one read, so its length is checked here too.
                if end > MAX_LINE {
                    return Ok(Line::TooLong);
                }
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
        stream: &mut Stream<S>,
        output: &mut Vec<u8>,
        into: &mut Vec<u8>,
        idle_timeout: Duration,
    ) -> io::Result<Fill> {
        Self::write(stream, output, idle_timeout).await?;
        into.reserve(8 * 1024);
        match tokio::time::timeout(idle_timeout, stream.read_buf(into)).await {
            Ok(Ok(0)) => Ok(Fill::Closed),
            Ok(Ok(_)) => Ok(Fill::Read),
            // A TLS client that hangs up without its close notice has closed all the same.
            Ok(Err(error)) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(Fill::Closed),
            Ok(Err(error)) => Err(error),
            Err(_) => Ok(Fill::Idle),
        }
    }
}

impl<S: AsyncRead + AsyncWrite + Unpin> Connection<S> {
    async fn write(
        stream: &mut Stream<S>,
        output: &mut Vec<u8>,
        idle_timeout: Duration,
    ) -> io::Result<()> {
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
