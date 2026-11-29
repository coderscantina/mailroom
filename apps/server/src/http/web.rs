//! The web app (decision 0001): embedded from `apps/web/dist` at build time, or read from
//! `--web-dir`. The web build writes `.br` and `.gz` next to each text file, and the server
//! sends the one the browser accepts. Client routes get `index.html`; without a build, a
//! placeholder page says how to make one.

use std::borrow::Cow;
use std::path::{Component, Path, PathBuf};

use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use rust_embed::RustEmbed;

use super::Ctx;

#[derive(RustEmbed)]
#[folder = "../web/dist/"]
#[allow_missing = true]
struct Embedded;

const IMMUTABLE: &str = "public, max-age=31536000, immutable";
const REVALIDATE: &str = "no-cache";

/// Where the files come from.
#[derive(Debug, Clone)]
pub enum WebSource {
    Embedded,
    Dir(PathBuf),
}

impl WebSource {
    pub fn new(web_dir: Option<&Path>) -> Self {
        web_dir.map_or(Self::Embedded, |dir| Self::Dir(dir.to_owned()))
    }

    async fn read(&self, path: &str) -> Option<Cow<'static, [u8]>> {
        match self {
            Self::Embedded => Embedded::get(path).map(|file| file.data),
            Self::Dir(dir) => {
                let relative = Path::new(path);
                // Only plain names: no `..`, no root, no drive.
                if !relative
                    .components()
                    .all(|c| matches!(c, Component::Normal(_)))
                {
                    return None;
                }
                tokio::fs::read(dir.join(relative))
                    .await
                    .ok()
                    .map(Cow::Owned)
            }
        }
    }
}

/// The fallback for every path outside `/api`, `/healthz` and `/mcp`.
pub async fn serve(State(ctx): State<Ctx>, request: Request) -> Response {
    if !matches!(*request.method(), Method::GET | Method::HEAD) {
        return super::api::method_not_allowed().await.into_response();
    }
    let path = request.uri().path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    let source = &ctx.web;

    if let Some(response) = file(source, path, request.headers()).await {
        return response;
    }
    // A missing file such as `/logo.png` or `/assets/old-hash.js` is a 404, never the app
    // under a file name and an immutable cache header.
    let last = path.rsplit('/').next().unwrap_or_default();
    if last.contains('.') && path != "index.html" {
        return (StatusCode::NOT_FOUND, "Not found").into_response();
    }
    match file(source, "index.html", request.headers()).await {
        Some(response) => response,
        None => placeholder(),
    }
}

/// `path` with the best encoding the browser accepts, or `None` when it does not exist.
async fn file(source: &WebSource, path: &str, headers: &HeaderMap) -> Option<Response> {
    let accepted = headers
        .get(header::ACCEPT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let mut found = None;
    for (encoding, suffix) in [("br", ".br"), ("gzip", ".gz")] {
        if accepts(accepted, encoding)
            && let Some(bytes) = source.read(&format!("{path}{suffix}")).await
        {
            found = Some((bytes, Some(encoding)));
            break;
        }
    }
    let (bytes, encoding) = match found {
        Some(hit) => hit,
        None => (source.read(path).await?, None),
    };

    let mime = mime_type(path);
    let cache = if path.starts_with("assets/") {
        IMMUTABLE
    } else {
        REVALIDATE
    };
    let mut response = bytes.into_owned().into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, mime);
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    headers.insert(header::VARY, HeaderValue::from_static("accept-encoding"));
    if let Some(encoding) = encoding {
        headers.insert(header::CONTENT_ENCODING, HeaderValue::from_static(encoding));
    }
    Some(response)
}

/// Whether `Accept-Encoding` lists `encoding` without `q=0`.
fn accepts(accept_encoding: &str, encoding: &str) -> bool {
    accept_encoding.split(',').any(|item| {
        let mut parts = item.split(';').map(str::trim);
        let name = parts.next().unwrap_or_default();
        let refused = parts.any(|p| {
            p.strip_prefix("q=")
                .is_some_and(|q| q.parse::<f32>() == Ok(0.0))
        });
        name.eq_ignore_ascii_case(encoding) && !refused
    })
}

fn mime_type(path: &str) -> HeaderValue {
    let guess = mime_guess::from_path(path).first_or_octet_stream();
    let text =
        guess.type_() == "text" || guess.subtype() == "javascript" || guess.subtype() == "json";
    let value = if text {
        format!("{}; charset=utf-8", guess.essence_str())
    } else {
        guess.essence_str().to_owned()
    };
    HeaderValue::from_str(&value).unwrap_or(HeaderValue::from_static("application/octet-stream"))
}

fn placeholder() -> Response {
    const PAGE: &str = r#"<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>Mailroom</title>
<style>body{font:14px/1.5 system-ui,sans-serif;max-width:36rem;margin:15vh auto;padding:0 1rem;color:#ddd;background:#111}code{background:#222;padding:.1rem .3rem;border-radius:4px}</style></head>
<body>
<h1>Mailroom is running</h1>
<p>This binary was built without the web app, so there is no UI to show. SMTP, the API at <code>/api</code> and <code>/healthz</code> work.</p>
<p>Build the UI with <code>bun install &amp;&amp; bun run build</code> in <code>apps/web</code>, then rebuild Mailroom, or start it with <code>--web-dir apps/web/dist</code>.</p>
</body>
</html>
"#;
    (
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, REVALIDATE),
        ],
        PAGE,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accept_encoding_honours_q_zero() {
        assert!(accepts("gzip, deflate, br, zstd", "br"));
        assert!(accepts("br;q=0.5", "br"));
        assert!(!accepts("br;q=0, gzip", "br"));
        assert!(!accepts("gzip", "br"));
        assert!(!accepts("", "gzip"));
    }

    #[test]
    fn text_types_carry_a_charset() {
        assert_eq!(mime_type("assets/app.js"), "text/javascript; charset=utf-8");
        assert_eq!(mime_type("index.html"), "text/html; charset=utf-8");
        assert_eq!(mime_type("favicon.svg"), "image/svg+xml");
    }
}
