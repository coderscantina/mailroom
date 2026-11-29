//! Who may talk to the server (decision 0005): the access token, the bind rule that requires
//! it, and the `Host`, `Origin` and `Sec-Fetch-Site` checks against DNS rebinding and
//! cross-site requests.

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

/// The shortest token startup accepts.
const MIN_TOKEN_CHARS: usize = 16;

/// The access rule of one server. Cheap to clone.
#[derive(Clone, Default)]
pub struct Access {
    token: Option<Arc<str>>,
    /// Lowercase host names a reverse proxy forwards in `Host`. Never set without a token.
    allowed_hosts: Arc<[String]>,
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
            allowed_hosts: Arc::default(),
        }
    }

    /// Reads the token from `--token-file`, else from `MAILROOM_TOKEN`. Refuses a token
    /// under 16 characters, and a non-loopback SMTP or HTTP bind or an `--allow-host`
    /// without a token.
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
        if let Some(token) = &token
            && token.chars().count() < MIN_TOKEN_CHARS
        {
            anyhow::bail!(
                "the access token is shorter than {MIN_TOKEN_CHARS} characters. \
                 Make one with `openssl rand -hex 24`"
            );
        }
        if token.is_none() && !args.allow_host.is_empty() {
            anyhow::bail!(
                "--allow-host makes Mailroom reachable through a reverse proxy, so it needs an access token. \
                 Write one to a file and pass --token-file <path>, or set MAILROOM_TOKEN"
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
            allowed_hosts: args
                .allow_host
                .iter()
                .map(|name| name.trim().to_ascii_lowercase())
                .collect(),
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

/// The API, MCP and the raw, html and part routes under `/api`: what a page on another site
/// must not reach. The UI itself stays frameable, so IDE preview panes work.
fn refuses_cross_site(path: &str) -> bool {
    path == "/api" || path.starts_with("/api/") || path == "/mcp" || path.starts_with("/mcp/")
}

/// Middleware: the `Host` check, the `Origin` check, the `Sec-Fetch-Site` check, then the
/// token.
pub async fn guard(State(access): State<Access>, request: Request, next: Next) -> Response {
    let headers = request.headers();
    let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) else {
        return forbidden_host("The request has no Host header.");
    };
    if !host_allowed(host, access.token_required(), &access.allowed_hosts) {
        return forbidden_host(
            "This Host is not one Mailroom answers to. Open it at localhost or an IP address.",
        );
    }
    if let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok())
        && !same_origin(origin, host, &access.allowed_hosts)
    {
        return forbidden_host("Requests from another origin are refused.");
    }
    if refuses_cross_site(request.uri().path())
        && headers
            .get("sec-fetch-site")
            .is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"cross-site"))
    {
        return forbidden_host("Requests from another site are refused.");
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
/// anyway, so any name is fine, such as a LAN name for a phone. Names from `--allow-host`
/// pass with any port.
fn host_allowed(host: &str, token_required: bool, allowed: &[String]) -> bool {
    let name = host_name(host).to_ascii_lowercase();
    token_required
        || allowed.contains(&name)
        || name.parse::<IpAddr>().is_ok()
        || name == "localhost"
        || name.ends_with(".localhost")
}

/// `Origin` names the same scheme-less authority as `Host`, or a host name from
/// `--allow-host` on any port, since a proxy on a port other than 80 or 443 forwards `Host`
/// without it. `null` never matches.
fn same_origin(origin: &str, host: &str, allowed: &[String]) -> bool {
    origin.split_once("://").is_some_and(|(_, authority)| {
        authority.eq_ignore_ascii_case(host)
            || allowed.contains(&host_name(authority).to_ascii_lowercase())
    })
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
        std::fs::write(&file, "s3cret-token-0123456789\n").unwrap();
        let path = file.to_str().unwrap();
        let access = Access::from_args(&args(&[
            "--http-bind",
            "0.0.0.0:8025",
            "--token-file",
            path,
        ]))
        .unwrap();
        assert!(access.accepts("s3cret-token-0123456789"));
        assert!(!access.accepts("s3cret-token-012345678"));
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
            assert!(host_allowed(host, false, &[]), "{host}");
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
            assert!(!host_allowed(host, false, &[]), "{host}");
            assert!(host_allowed(host, true, &[]), "{host}");
        }
        assert!(same_origin("http://localhost:8025", "localhost:8025", &[]));
        assert!(!same_origin("http://evil.test", "localhost:8025", &[]));
        assert!(!same_origin("null", "localhost:8025", &[]));
    }

    #[test]
    fn a_short_token_is_refused_from_any_source() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("token");
        std::fs::write(&file, "0123456789abcde\n").unwrap();
        let error =
            Access::from_args(&args(&["--token-file", file.to_str().unwrap()])).unwrap_err();
        assert!(error.to_string().contains("shorter than 16"), "{error}");
        std::fs::write(&file, "0123456789abcdef\n").unwrap();
        assert!(Access::from_args(&args(&["--token-file", file.to_str().unwrap()])).is_ok());
    }

    #[test]
    fn an_allowed_host_needs_a_token_and_passes_the_host_and_origin_checks() {
        let error = Access::from_args(&args(&["--allow-host", "mail.example.test"])).unwrap_err();
        assert!(error.to_string().contains("--allow-host"), "{error}");
        assert!(error.to_string().contains("--token-file"), "{error}");

        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("token");
        std::fs::write(&file, "0123456789abcdef").unwrap();
        let access = Access::from_args(&args(&[
            "--allow-host",
            "Mail.Example.test,other.test",
            "--token-file",
            file.to_str().unwrap(),
        ]))
        .unwrap();
        let allowed = &access.allowed_hosts;
        assert_eq!(allowed.as_ref(), ["mail.example.test", "other.test"]);
        assert!(host_allowed("mail.example.test:8443", false, allowed));
        assert!(!host_allowed("evil.test", false, allowed));
        assert!(same_origin(
            "https://mail.example.test:8443",
            "mail.example.test",
            allowed
        ));
        assert!(!same_origin(
            "https://evil.test",
            "mail.example.test",
            allowed
        ));
    }

    #[test]
    fn cross_site_checks_cover_the_api_and_mcp_but_not_the_ui() {
        for path in ["/api/messages", "/api/messages/x/html", "/mcp"] {
            assert!(refuses_cross_site(path), "{path}");
        }
        for path in ["/", "/inboxes/shop", "/assets/app.js", "/healthz"] {
            assert!(!refuses_cross_site(path), "{path}");
        }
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
