//! Who may talk to the server (decision 0005): the access token, the bind rule that requires
//! it, and the `Host` and `Origin` checks against DNS rebinding.

use std::net::IpAddr;
use std::sync::Arc;

use anyhow::Context as _;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use mailroom_api::ErrorCode;

use super::error::Failure;
use crate::config::ServeArgs;

/// The UI's session cookie. It holds the token, HttpOnly and SameSite=Strict.
pub const COOKIE: &str = "mailroom_session";

/// The access rule of one server. Cheap to clone.
#[derive(Clone, Default)]
pub struct Access {
    token: Option<Arc<str>>,
}

impl std::fmt::Debug for Access {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never print the token.
        f.debug_struct("Access")
            .field("token", &self.token.as_ref().map(|_| "<set>"))
            .finish()
    }
}

impl Access {
    /// A server that needs `token` on every API request.
    pub fn with_token(token: &str) -> Self {
        Self {
            token: Some(token.into()),
        }
    }

    /// Reads the token from `--token-file`, else from `MAILROOM_TOKEN`, and refuses a
    /// non-loopback SMTP or HTTP bind without one.
    pub fn from_args(args: &ServeArgs) -> anyhow::Result<Self> {
        let token = match &args.token_file {
            Some(path) => Some(
                std::fs::read_to_string(path)
                    .with_context(|| format!("cannot read the token file {}", path.display()))?,
            ),
            None => std::env::var("MAILROOM_TOKEN").ok(),
        };
        let token = token.map(|t| t.trim().to_owned());
        if token.as_deref() == Some("") {
            anyhow::bail!(
                "the access token is empty; put a random string in the token file or MAILROOM_TOKEN"
            );
        }
        for (name, addr) in [("HTTP", args.http_bind), ("SMTP", args.smtp_bind)] {
            if token.is_none() && !addr.ip().is_loopback() {
                anyhow::bail!(
                    "{name} binds to {addr}, which is reachable from other machines, so Mailroom needs an access token. \
                     Write one to a file and pass --token-file <path>, or set MAILROOM_TOKEN"
                );
            }
        }
        Ok(Self {
            token: token.map(Into::into),
        })
    }

    pub fn token_required(&self) -> bool {
        self.token.is_some()
    }

    /// Whether `candidate` is the token, compared in constant time. Without a token
    /// everything matches.
    pub fn accepts(&self, candidate: &str) -> bool {
        self.token
            .as_deref()
            .is_none_or(|token| constant_time_eq(token.as_bytes(), candidate.as_bytes()))
    }

    /// A bearer header or the session cookie carries the token.
    fn authorized(&self, headers: &HeaderMap) -> bool {
        if self.token.is_none() {
            return true;
        }
        let bearer = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "));
        if bearer.is_some_and(|t| self.accepts(t.trim())) {
            return true;
        }
        cookie(headers, COOKIE).is_some_and(|t| self.accepts(t))
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// The value of cookie `name`, if the request carries it.
pub fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find_map(|(key, value)| (key == name).then_some(value))
}

/// Paths that need the token: the API and MCP. `/healthz`, the token prompt and the web
/// app's files do not; the files hold no mail.
fn needs_token(method: &Method, path: &str) -> bool {
    let api =
        path == "/api" || path.starts_with("/api/") || path == "/mcp" || path.starts_with("/mcp/");
    api && !(method == Method::POST && path == "/api/session")
}

/// Middleware: the `Host` check, the `Origin` check, then the token.
pub async fn guard(State(access): State<Access>, request: Request, next: Next) -> Response {
    let headers = request.headers();
    let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) else {
        return forbidden_host("The request has no Host header.");
    };
    if !host_allowed(host, access.token_required()) {
        return forbidden_host(
            "This Host is not one Mailroom answers to. Open it at localhost or an IP address.",
        );
    }
    if let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok())
        && !same_origin(origin, host)
    {
        return forbidden_host("Requests from another origin are refused.");
    }
    if needs_token(request.method(), request.uri().path()) && !access.authorized(headers) {
        return Failure::unauthorized().into_response();
    }
    next.run(request).await
}

fn forbidden_host(message: &str) -> Response {
    Failure::new(ErrorCode::ForbiddenHost, message).into_response()
}

/// The host name of a `Host` value: `localhost:8025` gives `localhost`, `[::1]:8025` gives
/// `::1`. Empty when anything but a port follows the closing bracket, as in
/// `[::1].evil.test`.
fn host_name(host: &str) -> &str {
    if let Some(rest) = host.strip_prefix('[') {
        let (name, after) = rest.split_once(']').unwrap_or_default();
        let port = after.strip_prefix(':').unwrap_or(after);
        let only_port = after.is_empty() || after.starts_with(':');
        return match only_port && port.bytes().all(|b| b.is_ascii_digit()) {
            true => name,
            false => "",
        };
    }
    host.rsplit_once(':').map_or(host, |(name, port)| {
        if port.chars().all(|c| c.is_ascii_digit()) {
            name
        } else {
            host
        }
    })
}

/// A rebinding page reaches the server under its own DNS name, so names other than
/// `localhost` are refused. IP literals are safe. With a token the token blocks that page
/// anyway, so any name is fine, such as a LAN name for a phone.
fn host_allowed(host: &str, token_required: bool) -> bool {
    let name = host_name(host).to_ascii_lowercase();
    token_required
        || name.parse::<IpAddr>().is_ok()
        || name == "localhost"
        || name.ends_with(".localhost")
}

/// `Origin` names the same scheme-less authority as `Host`. `null` never matches.
fn same_origin(origin: &str, host: &str) -> bool {
    origin
        .split_once("://")
        .is_some_and(|(_, authority)| authority.eq_ignore_ascii_case(host))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    use crate::config::{Cli, Command};

    fn args(extra: &[&str]) -> ServeArgs {
        let mut argv = vec!["mailroom", "serve"];
        argv.extend_from_slice(extra);
        let Command::Serve(args) = Cli::try_parse_from(argv).unwrap().command else {
            unreachable!("parsed serve")
        };
        args
    }

    #[test]
    fn a_public_bind_needs_a_token() {
        let error = Access::from_args(&args(&["--http-bind", "0.0.0.0:8025"])).unwrap_err();
        assert!(error.to_string().contains("--token-file"), "{error}");
        let error = Access::from_args(&args(&["--smtp-bind", "192.168.1.5:1025"])).unwrap_err();
        assert!(
            error
                .to_string()
                .starts_with("SMTP binds to 192.168.1.5:1025"),
            "{error}"
        );
        assert!(!Access::from_args(&args(&[])).unwrap().token_required());

        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("token");
        std::fs::write(&file, "s3cret\n").unwrap();
        let path = file.to_str().unwrap();
        let access = Access::from_args(&args(&[
            "--http-bind",
            "0.0.0.0:8025",
            "--token-file",
            path,
        ]))
        .unwrap();
        assert!(access.accepts("s3cret"));
        assert!(!access.accepts("s3cre"));
        std::fs::write(&file, "  \n").unwrap();
        assert!(Access::from_args(&args(&["--token-file", path])).is_err());
    }

    #[test]
    fn hosts_are_localhost_or_ip_literals_without_a_token() {
        for host in [
            "localhost:8025",
            "LOCALHOST",
            "app.localhost:8025",
            "127.0.0.1:8025",
            "[::1]:8025",
            "192.168.1.5",
        ] {
            assert!(host_allowed(host, false), "{host}");
        }
        for host in [
            "evil.test:8025",
            "localhost.evil.test",
            "mailroom",
            "127.0.0.1.evil.test",
            "[::1].evil.test",
            "[::1]evil.test:8025",
            "[::1",
        ] {
            assert!(!host_allowed(host, false), "{host}");
            assert!(host_allowed(host, true), "{host}");
        }
        assert!(same_origin("http://localhost:8025", "localhost:8025"));
        assert!(!same_origin("http://evil.test", "localhost:8025"));
        assert!(!same_origin("null", "localhost:8025"));
    }

    #[test]
    fn the_cookie_is_found_among_others() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            "a=1; mailroom_session=tok; b=2".parse().unwrap(),
        );
        assert_eq!(cookie(&headers, COOKIE), Some("tok"));
        assert!(Access::with_token("tok").authorized(&headers));
        assert!(!Access::with_token("other").authorized(&headers));
    }
}
