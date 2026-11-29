//! SMTP sessions over real TCP with a raw socket client, for what lettre does not send:
//! long lines, pipelined DATA and exact replies.

mod common;

use common::Server;
use mailroom_server::clock::Clock;
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};

/// Reads replies line by line.
struct Replies(BufReader<OwnedReadHalf>);

impl Replies {
    /// The next reply, skipping the `250-` lines of a multi-line one.
    async fn next(&mut self) -> String {
        loop {
            let mut line = String::new();
            let read = self.0.read_line(&mut line).await.unwrap();
            assert!(read > 0, "the server closed the connection");
            if line.as_bytes().get(3) != Some(&b'-') {
                return line.trim_end().to_owned();
            }
        }
    }
}

async fn connect(server: &Server) -> (Replies, OwnedWriteHalf) {
    let (read, write) = TcpStream::connect(server.smtp).await.unwrap().into_split();
    let mut replies = Replies(BufReader::new(read));
    assert!(replies.next().await.starts_with("220 "));
    (replies, write)
}

/// A message whose body is one line of `len` bytes.
fn one_line_message(n: usize, len: usize) -> String {
    let line: String = (0..len)
        .map(|i| char::from(b'a' + ((i + n) % 26) as u8))
        .collect();
    format!("Subject: Long {n}\r\n\r\n{line}\r\n")
}

const TRANSACTION: &str = "MAIL FROM:<app@example.test>\r\nRCPT TO:<user@example.test>\r\nDATA\r\n";

/// The milestone 05 benchmark stalled at about the 58th 50 KB one-line message of a session:
/// code extraction took a second for each. Both ways a sender can write them arrive complete
/// and in seconds: everything at once without reading a reply, which fills the socket
/// buffers many times over, and one message per reply.
#[tokio::test]
async fn long_one_line_messages_arrive_complete_pipelined_and_one_at_a_time() {
    const MESSAGES: usize = 60;
    const LINE: usize = 50 * 1024;
    let server = Server::start(Clock::system(), &[]).await;
    let messages: Vec<String> = (0..MESSAGES).map(|n| one_line_message(n, LINE)).collect();

    // Pipelined: one write of 3 MB, read by nobody but the server.
    let (mut replies, mut write) = connect(&server).await;
    let mut wire = String::from("EHLO bench.test\r\n");
    for message in &messages {
        wire.push_str(TRANSACTION);
        wire.push_str(message);
        wire.push_str(".\r\n");
    }
    wire.push_str("QUIT\r\n");
    let writer = tokio::spawn(async move {
        write.write_all(wire.as_bytes()).await.unwrap();
        write
    });
    assert!(replies.next().await.starts_with("250 "));
    for n in 0..MESSAGES {
        for expected in ["250 2.1.0", "250 2.1.5", "354 ", "250 2.0.0 Ok: queued as"] {
            let reply = replies.next().await;
            assert!(reply.starts_with(expected), "message {n}: {reply}");
        }
    }
    assert!(replies.next().await.starts_with("221 "));
    drop(writer.await.unwrap());

    // One at a time: the body goes out after the 354, the next message after the 250.
    let (mut replies, mut write) = connect(&server).await;
    for (n, message) in messages.iter().enumerate() {
        write.write_all(TRANSACTION.as_bytes()).await.unwrap();
        for expected in ["250 2.1.0", "250 2.1.5", "354 "] {
            assert!(replies.next().await.starts_with(expected), "message {n}");
        }
        write
            .write_all(format!("{message}.\r\n").as_bytes())
            .await
            .unwrap();
        let reply = replies.next().await;
        assert!(reply.starts_with("250 2.0.0 Ok: queued as"), "{n}: {reply}");
    }

    // Both sessions stored every message byte for byte, in order.
    let stored = server.messages(None).await;
    assert_eq!(stored.len(), 2 * MESSAGES);
    for (index, summary) in stored.iter().rev().enumerate() {
        let raw = server.state.store.raw(summary.id).await.unwrap().unwrap();
        assert!(
            raw == messages[index % MESSAGES].as_bytes(),
            "message {index} changed in transit"
        );
    }
}
