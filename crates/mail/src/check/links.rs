//! The link check: a HEAD request to each distinct `http` and `https` link, GET when HEAD
//! fails, redirects followed by hand so each one is shown. It runs only when someone starts
//! it, never on ingest (technical briefing, Security and privacy).
//!
//! A verify, reset or magic link is one-time: some frameworks answer HEAD with their GET
//! handler, so a request can use it up. Those links are skipped unless the caller asks.
//!
//! Requests go straight to the link's host: proxies from the environment are not used, so a
//! link to `localhost` reaches the developer's app.

use std::collections::HashMap;
use std::error::Error as _;
use std::net::SocketAddr;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use mailroom_api::check::{LinkCheck, LinkError, Redirect};
use mailroom_api::extract::LinkKind;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::{Method, StatusCode, Url};
use tokio::sync::Semaphore;
use tokio::time::Instant;

/// The limits from the API contract.
#[derive(Debug, Clone)]
pub struct LinkLimits {
    /// Distinct links checked; the rest are left out.
    pub links: usize,
    /// Requests in flight.
    pub concurrent: usize,
    /// Requests in flight to one host.
    pub per_host: usize,
    /// From the first request of a link to its final answer.
    pub per_link: Duration,
    /// The whole check.
    pub total: Duration,
    pub redirects: usize,
}

impl Default for LinkLimits {
    fn default() -> Self {
        Self {
            links: 200,
            concurrent: 8,
            per_host: 2,
            per_link: Duration::from_secs(5),
            total: Duration::from_secs(30),
            redirects: 5,
        }
    }
}

/// A link the check answers for, and whether it gets a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkTarget {
    pub url: String,
    /// A one-time link that was not asked for: answered as skipped, never requested.
    pub skip: bool,
}

/// The HTTP client could not be set up.
#[derive(Debug, thiserror::Error)]
#[error("the link check cannot start: {0}")]
pub struct LinkCheckSetup(String);

/// Checks links. Cheap to create: the HTTP client is built on the first check.
pub struct LinkChecker {
    limits: LinkLimits,
    resolver: Arc<dyn Resolve>,
    client: OnceLock<Result<reqwest::Client, String>>,
}

impl Default for LinkChecker {
    fn default() -> Self {
        Self::new(LinkLimits::default(), Arc::new(SystemResolver))
    }
}

impl std::fmt::Debug for LinkChecker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinkChecker")
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}

impl LinkChecker {
    /// A checker with these limits that looks names up with `resolver`.
    pub fn new(limits: LinkLimits, resolver: Arc<dyn Resolve>) -> Self {
        Self {
            limits,
            resolver,
            client: OnceLock::new(),
        }
    }

    /// The distinct `http` and `https` links of `links`, in order, up to the link limit. A URL
    /// that is a one-time link anywhere in the message is skipped unless `include_one_time`.
    pub fn select(
        &self,
        links: impl IntoIterator<Item = (String, LinkKind)>,
        include_one_time: bool,
    ) -> Vec<LinkTarget> {
        let mut targets: Vec<LinkTarget> = Vec::new();
        let mut index: HashMap<String, usize> = HashMap::new();
        for (url, kind) in links {
            let lower = url.get(..8).unwrap_or(&url).to_ascii_lowercase();
            if !(lower.starts_with("http://") || lower.starts_with("https://")) {
                continue;
            }
            let skip = kind.finishes_a_flow() && !include_one_time;
            match index.get(&url) {
                Some(&at) => targets[at].skip |= skip,
                None if targets.len() < self.limits.links => {
                    index.insert(url.clone(), targets.len());
                    targets.push(LinkTarget { url, skip });
                }
                None => {}
            }
        }
        targets
    }

    /// Requests each target that is not skipped, at most [`LinkLimits::concurrent`] at a
    /// time, and answers in the order given. Pass the output of [`LinkChecker::select`].
    pub async fn check(&self, targets: Vec<LinkTarget>) -> Result<Vec<LinkCheck>, LinkCheckSetup> {
        let client = self
            .client
            .get_or_init(|| build_client(Arc::clone(&self.resolver)))
            .clone()
            .map_err(LinkCheckSetup)?;
        let deadline = Instant::now() + self.limits.total;
        let all = Arc::new(Semaphore::new(self.limits.concurrent.max(1)));
        let mut hosts: HashMap<String, Arc<Semaphore>> = HashMap::new();
        let mut tasks = tokio::task::JoinSet::new();
        let urls: Vec<String> = targets.iter().map(|target| target.url.clone()).collect();
        let mut results: Vec<Option<LinkCheck>> = vec![None; urls.len()];
        for (index, target) in targets.iter().enumerate() {
            if target.skip {
                results[index] = Some(skipped(&target.url));
                continue;
            }
            let url = &target.url;
            let parsed = Url::parse(url)
                .ok()
                .filter(|u| matches!(u.scheme(), "http" | "https"));
            let host = parsed
                .as_ref()
                .and_then(Url::host_str)
                .unwrap_or_default()
                .to_ascii_lowercase();
            let host = Arc::clone(
                hosts
                    .entry(host)
                    .or_insert_with(|| Arc::new(Semaphore::new(self.limits.per_host.max(1)))),
            );
            let all = Arc::clone(&all);
            let client = client.clone();
            let limits = self.limits.clone();
            let url = url.clone();
            tasks.spawn(async move {
                let result = match parsed {
                    None => failed(&url, LinkError::InvalidUrl, Duration::ZERO),
                    Some(parsed) => {
                        let permits = async {
                            let all = all.acquire_owned().await;
                            let host = host.acquire_owned().await;
                            (all, host)
                        };
                        match tokio::time::timeout_at(deadline, permits).await {
                            Err(_) => failed(&url, LinkError::Timeout, Duration::ZERO),
                            Ok(_permits) => {
                                let started = Instant::now();
                                let until = deadline.min(started + limits.per_link);
                                let chain = follow(&client, parsed, &url, limits.redirects);
                                match tokio::time::timeout_at(until, chain).await {
                                    Ok(result) => result.finish(started.elapsed()),
                                    Err(_) => failed(&url, LinkError::Timeout, started.elapsed()),
                                }
                            }
                        }
                    }
                };
                (index, result)
            });
        }
        while let Some(done) = tasks.join_next().await {
            if let Ok((index, result)) = done {
                results[index] = Some(result);
            }
        }
        Ok(results
            .into_iter()
            .zip(urls)
            .map(|(result, url)| {
                result.unwrap_or_else(|| failed(&url, LinkError::Protocol, Duration::ZERO))
            })
            .collect())
    }
}

/// A link's answer before its time is known.
struct Outcome {
    url: String,
    status: Option<u16>,
    final_url: Option<String>,
    redirects: Vec<Redirect>,
    error: Option<LinkError>,
}

impl Outcome {
    fn finish(self, elapsed: Duration) -> LinkCheck {
        LinkCheck {
            ok: self.error.is_none() && self.status.is_some_and(|s| (200..300).contains(&s)),
            url: self.url,
            status: self.status,
            final_url: self.final_url,
            redirects: self.redirects,
            error: self.error,
            skipped: false,
            ms: u32::try_from(elapsed.as_millis()).unwrap_or(u32::MAX),
        }
    }
}

fn skipped(url: &str) -> LinkCheck {
    LinkCheck {
        skipped: true,
        ..Outcome {
            url: url.to_owned(),
            status: None,
            final_url: None,
            redirects: Vec::new(),
            error: None,
        }
        .finish(Duration::ZERO)
    }
}

fn failed(url: &str, error: LinkError, elapsed: Duration) -> LinkCheck {
    Outcome {
        url: url.to_owned(),
        status: None,
        final_url: None,
        redirects: Vec::new(),
        error: Some(error),
    }
    .finish(elapsed)
}

/// Requests `url` and each redirect after it, up to `max_redirects`.
async fn follow(
    client: &reqwest::Client,
    mut current: Url,
    original: &str,
    max_redirects: usize,
) -> Outcome {
    let mut outcome = Outcome {
        url: original.to_owned(),
        status: None,
        final_url: None,
        redirects: Vec::new(),
        error: None,
    };
    loop {
        let response = match request(client, &current).await {
            Ok(response) => response,
            Err(error) => {
                outcome.error = Some(error);
                return outcome;
            }
        };
        let status = response.status();
        outcome.status = Some(status.as_u16());
        let location = response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|location| current.join(location).ok());
        match location {
            Some(next) if status.is_redirection() => {
                if outcome.redirects.len() == max_redirects {
                    outcome.error = Some(LinkError::TooManyRedirects);
                    return outcome;
                }
                outcome.redirects.push(Redirect {
                    status: status.as_u16(),
                    url: next.to_string(),
                });
                outcome.final_url = Some(next.to_string());
                current = next;
            }
            _ => return outcome,
        }
    }
}

/// HEAD, then GET when HEAD fails: some servers refuse HEAD or answer it wrongly. The GET
/// body is not read.
async fn request(client: &reqwest::Client, url: &Url) -> Result<reqwest::Response, LinkError> {
    match client.request(Method::HEAD, url.clone()).send().await {
        Ok(response) if response.status() < StatusCode::BAD_REQUEST => Ok(response),
        Err(error) if !matches!(classify(&error), LinkError::Protocol) => Err(classify(&error)),
        _ => client
            .request(Method::GET, url.clone())
            .send()
            .await
            .map_err(|error| classify(&error)),
    }
}

fn classify(error: &reqwest::Error) -> LinkError {
    if error.is_timeout() {
        return LinkError::Timeout;
    }
    let mut source = error.source();
    while let Some(cause) = source {
        if cause.is::<DnsFailure>() {
            return LinkError::Dns;
        }
        if is_tls(cause) {
            return LinkError::Tls;
        }
        source = cause.source();
    }
    if error.is_connect() {
        LinkError::Connect
    } else if error.is_builder() {
        LinkError::InvalidUrl
    } else {
        LinkError::Protocol
    }
}

/// A rustls error, also inside the nested I/O errors the connector wraps it in, which
/// `source()` skips.
fn is_tls(error: &(dyn std::error::Error + 'static)) -> bool {
    if error.is::<rustls::Error>() {
        return true;
    }
    match error
        .downcast_ref::<std::io::Error>()
        .and_then(std::io::Error::get_ref)
    {
        Some(inner) => is_tls(inner),
        None => false,
    }
}

fn build_client(resolver: Arc<dyn Resolve>) -> Result<reqwest::Client, String> {
    use rustls_platform_verifier::BuilderVerifierExt as _;

    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_platform_verifier()
        .map_err(|e| e.to_string())?
        .with_no_client_auth();
    reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        .dns_resolver(resolver)
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .user_agent("Mailroom link check")
        .build()
        .map_err(|e| e.to_string())
}

/// A name that does not resolve. The check reports it as [`LinkError::Dns`].
#[derive(Debug, thiserror::Error)]
#[error("{0} does not resolve")]
pub struct DnsFailure(pub String);

/// Looks names up with the operating system, as a browser would.
#[derive(Debug)]
pub struct SystemResolver;

impl Resolve for SystemResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let addrs: Vec<SocketAddr> = match tokio::net::lookup_host((host.as_str(), 0)).await {
                Ok(addrs) => addrs.collect(),
                Err(_) => Vec::new(),
            };
            if addrs.is_empty() {
                return Err(Box::new(DnsFailure(host)) as Box<dyn std::error::Error + Send + Sync>);
            }
            Ok(Box::new(addrs.into_iter()) as Addrs)
        })
    }
}
