//! A small HTTP client for the running server: plain HTTP, the bearer token when there is
//! one, and the API's error body turned into a sentence.

use anyhow::Context as _;
use http_body_util::{BodyExt as _, Full};
use hyper::body::Bytes;
use hyper::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use hyper::{Method, Request, StatusCode};
use hyper_util::client::legacy::Client as Http;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use mailroom_api::ErrorBody;
use serde::de::DeserializeOwned;

use super::Remote;

/// A connection to one Mailroom.
#[derive(Clone)]
pub struct Client {
    /// `http://host:port`, plus a path prefix when the URL has one, without a trailing `/`.
    base: String,
    token: Option<String>,
    http: Http<HttpConnector, Full<Bytes>>,
}

/// A response, read to the end.
#[derive(Debug)]
pub struct Reply {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Bytes,
}

impl Client {
    /// The token comes from `--token-file`, else from `MAILROOM_TOKEN`.
    pub fn new(remote: &Remote) -> anyhow::Result<Self> {
        let base = remote.url.trim().trim_end_matches('/');
        if !base.starts_with("http://") {
            anyhow::bail!(
                "--url is the server's http:// address, such as http://127.0.0.1:8025, not {base}"
            );
        }
        let token = match &remote.token_file {
            Some(path) => Some(
                std::fs::read_to_string(path)
                    .with_context(|| format!("cannot read the token file {}", path.display()))?,
            ),
            None => std::env::var("MAILROOM_TOKEN").ok(),
        };
        Ok(Self {
            base: base.to_owned(),
            token: token
                .map(|token| token.trim().to_owned())
                .filter(|token| !token.is_empty()),
            http: Http::builder(TokioExecutor::new()).build_http(),
        })
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    /// Sends one request. `path` starts with `/` and may hold a query string.
    pub async fn send(
        &self,
        method: Method,
        path: &str,
        headers: &[(HeaderName, String)],
        body: Vec<u8>,
    ) -> anyhow::Result<Reply> {
        let mut request = Request::builder()
            .method(method)
            .uri(format!("{}{path}", self.base));
        if let Some(token) = &self.token {
            request = request.header(AUTHORIZATION, format!("Bearer {token}"));
        }
        for (name, value) in headers {
            request = request.header(name, HeaderValue::from_str(value)?);
        }
        let request = request.body(Full::new(Bytes::from(body)))?;
        let response = self.http.request(request).await.map_err(|error| {
            anyhow::anyhow!(
                "cannot reach Mailroom at {}: {}. Start it with `mailroom serve`, or pass --url",
                self.base,
                root_cause(&error)
            )
        })?;
        let (parts, body) = response.into_parts();
        let body = body
            .collect()
            .await
            .with_context(|| format!("the answer from {} broke off", self.base))?
            .to_bytes();
        Ok(Reply {
            status: parts.status,
            headers: parts.headers,
            body,
        })
    }

    pub async fn get<T: DeserializeOwned>(&self, path: &str) -> anyhow::Result<T> {
        self.send(Method::GET, path, &[], Vec::new()).await?.json()
    }

    /// Posts a message for `POST /api/messages`.
    pub async fn post_message<T: DeserializeOwned>(
        &self,
        path: &str,
        raw: Vec<u8>,
    ) -> anyhow::Result<T> {
        let headers = [(CONTENT_TYPE, "message/rfc822".to_owned())];
        self.send(Method::POST, path, &headers, raw).await?.json()
    }
}

impl Reply {
    /// The body as `T` on success, else the API's error message.
    pub fn json<T: DeserializeOwned>(self) -> anyhow::Result<T> {
        if !self.status.is_success() {
            anyhow::bail!("{}", self.error_message());
        }
        serde_json::from_slice(&self.body).context("the server sent JSON this mailroom cannot read")
    }

    /// The `message` of an error body, or the status when the body is not one.
    pub fn error_message(&self) -> String {
        match serde_json::from_slice::<ErrorBody>(&self.body) {
            Ok(body) => body.error.message,
            Err(_) => format!("the server answered {}", self.status),
        }
    }
}

/// A query string from pairs, `?a=1&b=2`, percent-encoded. Empty without pairs.
pub fn query<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> String {
    let encoded: Vec<String> = pairs
        .into_iter()
        .map(|(key, value)| format!("{}={}", encode(key), encode(value)))
        .collect();
    match encoded.is_empty() {
        true => String::new(),
        false => format!("?{}", encoded.join("&")),
    }
}

/// Percent-encodes everything but the URL's unreserved characters.
pub fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(char::from(byte));
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn root_cause(error: &dyn std::error::Error) -> String {
    let mut cause = error;
    while let Some(source) = cause.source() {
        cause = source;
    }
    cause.to_string()
}
