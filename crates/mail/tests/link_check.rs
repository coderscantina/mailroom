//! The link check against a local HTTP server. Names ending in `.test` resolve to it and
//! every other name fails to resolve, so nothing leaves the machine.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mailroom_api::check::{LinkError, Redirect};
use mailroom_api::extract::LinkKind;
use mailroom_mail::check::{
    Addrs, DnsFailure, LinkChecker, LinkLimits, LinkTarget, Name, Resolve, Resolving,
};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;

#[derive(Default)]
struct Seen {
    requests: Mutex<Vec<String>>,
    in_flight: AtomicUsize,
    most_in_flight: AtomicUsize,
}

/// Serves `/ok` 200, `/moved` 301 to `/ok`, `/missing` 404, `/slow` after 2 s, `/no-head`
/// 405 to HEAD and 200 to GET, `/loop` redirecting to itself and `/busy` 200 after 100 ms.
async fn server() -> (SocketAddr, Arc<Seen>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let seen = Arc::new(Seen::default());
    let shared = Arc::clone(&seen);
    tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let seen = Arc::clone(&shared);
            tokio::spawn(async move {
                let mut head = Vec::new();
                let mut buf = [0u8; 1024];
                while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    head.extend_from_slice(&buf[..n]);
                }
                let head = String::from_utf8_lossy(&head).into_owned();
                let mut line = head.lines().next().unwrap_or_default().split(' ');
                let (method, path) = (
                    line.next().unwrap_or_default(),
                    line.next().unwrap_or_default(),
                );
                seen.requests
                    .lock()
                    .unwrap()
                    .push(format!("{method} {path}"));
                let now = seen.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                seen.most_in_flight.fetch_max(now, Ordering::SeqCst);
                let status = match (method, path.split('?').next().unwrap_or_default()) {
                    (_, "/ok") => "200 OK",
                    (_, "/moved") => "301 Moved Permanently\r\nLocation: /ok",
                    (_, "/loop") => "302 Found\r\nLocation: /loop",
                    (_, "/missing") => "404 Not Found",
                    ("HEAD", "/no-head") => "405 Method Not Allowed",
                    (_, "/no-head") => "200 OK",
                    (_, "/slow") => {
                        tokio::time::sleep(Duration::from_secs(2)).await;
                        "200 OK"
                    }
                    (_, "/busy") => {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        "200 OK"
                    }
                    _ => "500 Internal Server Error",
                };
                seen.in_flight.fetch_sub(1, Ordering::SeqCst);
                let response =
                    format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                let _ = socket.write_all(response.as_bytes()).await;
            });
        }
    });
    (addr, seen)
}

struct TestResolver(SocketAddr);

impl Resolve for TestResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let (host, addr) = (name.as_str().to_owned(), self.0);
        Box::pin(async move {
            if host.ends_with(".test") {
                Ok(Box::new(std::iter::once(addr)) as Addrs)
            } else {
                Err(Box::new(DnsFailure(host)) as Box<dyn std::error::Error + Send + Sync>)
            }
        })
    }
}

fn checker(addr: SocketAddr) -> LinkChecker {
    let limits = LinkLimits {
        per_link: Duration::from_millis(500),
        ..LinkLimits::default()
    };
    LinkChecker::new(limits, Arc::new(TestResolver(addr)))
}

fn targets(urls: Vec<String>) -> Vec<LinkTarget> {
    urls.into_iter()
        .map(|url| LinkTarget { url, skip: false })
        .collect()
}

#[tokio::test]
async fn reports_ok_redirect_not_found_timeout_and_dns_failure() {
    let (addr, _) = server().await;
    let base = format!("http://shop.test:{}", addr.port());
    let urls = ["/ok", "/moved", "/missing", "/slow"]
        .map(|path| format!("{base}{path}"))
        .into_iter()
        .chain([format!("http://nowhere.invalid:{}/ok", addr.port())])
        .collect();
    let results = checker(addr).check(targets(urls)).await.unwrap();
    let summary: Vec<_> = results
        .iter()
        .map(|r| (r.ok, r.status, r.final_url.clone(), r.error))
        .collect();
    assert_eq!(
        summary,
        [
            (true, Some(200), None, None),
            (true, Some(200), Some(format!("{base}/ok")), None),
            (false, Some(404), None, None),
            (false, None, None, Some(LinkError::Timeout)),
            (false, None, None, Some(LinkError::Dns)),
        ]
    );
    assert_eq!(
        results[1].redirects,
        [Redirect {
            status: 301,
            url: format!("{base}/ok")
        }]
    );
    assert!(
        results[3].ms >= 500,
        "the timeout waited {} ms",
        results[3].ms
    );
}

#[tokio::test]
async fn falls_back_to_get_when_head_is_refused() {
    let (addr, seen) = server().await;
    let url = format!("http://shop.test:{}/no-head", addr.port());
    let results = checker(addr).check(targets(vec![url])).await.unwrap();
    assert_eq!((results[0].ok, results[0].status), (true, Some(200)));
    assert_eq!(
        *seen.requests.lock().unwrap(),
        ["HEAD /no-head", "GET /no-head"]
    );
}

#[tokio::test]
async fn stops_after_five_redirects() {
    let (addr, _) = server().await;
    let url = format!("http://shop.test:{}/loop", addr.port());
    let results = checker(addr).check(targets(vec![url])).await.unwrap();
    assert_eq!(results[0].error, Some(LinkError::TooManyRedirects));
    assert_eq!(results[0].redirects.len(), 5);
}

#[tokio::test]
async fn sends_at_most_two_requests_to_one_host_at_a_time() {
    let (addr, seen) = server().await;
    let urls = (0..6)
        .map(|n| format!("http://shop.test:{}/busy?n={n}", addr.port()))
        .collect();
    let results = checker(addr).check(targets(urls)).await.unwrap();
    assert!(results.iter().all(|result| result.ok));
    assert_eq!(seen.most_in_flight.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn one_time_links_get_no_request_unless_asked() {
    let (addr, seen) = server().await;
    let base = format!("http://shop.test:{}", addr.port());
    let links = || {
        [("/ok", LinkKind::Other), ("/reset", LinkKind::Reset)]
            .map(|(path, kind)| (format!("{base}{path}"), kind))
    };
    let checker = checker(addr);

    let results = checker.check(checker.select(links(), false)).await.unwrap();
    assert_eq!(
        results.iter().map(|r| r.skipped).collect::<Vec<_>>(),
        [false, true]
    );
    assert_eq!((results[1].ok, results[1].status), (false, None));
    assert_eq!(*seen.requests.lock().unwrap(), ["HEAD /ok"]);

    let results = checker.check(checker.select(links(), true)).await.unwrap();
    assert!(results.iter().all(|r| !r.skipped));
    assert!(
        seen.requests
            .lock()
            .unwrap()
            .contains(&"HEAD /reset".to_owned())
    );
}
