//! Server resources: info, health, the token prompt and the inbox list.

use std::path::Path;

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use mailroom_api::{
    ErrorBody, Health, HealthStatus, HttpInfo, InboxList, Info, SessionRequest, SmtpInfo, TlsMode,
};

use super::Ctx;
use super::access::COOKIE;
use super::error::{Failure, JsonBody};
use crate::config::SmtpTls;

const VERSION: &str = env!("MAILROOM_VERSION");

/// How long the UI stays signed in on one browser.
const SESSION_MAX_AGE: u32 = 30 * 24 * 60 * 60;

/// What this server runs and holds.
#[utoipa::path(
    get,
    path = "/api/info",
    tag = "server",
    responses(
        (status = 200, description = "The server", body = Info),
        (status = "default", description = "An error", body = ErrorBody),
    )
)]
pub async fn info(State(ctx): State<Ctx>) -> Result<Json<Info>, Failure> {
    let state = &ctx.state;
    let inboxes = state.store.inboxes().await?;
    let message_count = inboxes.iter().map(|inbox| inbox.total).sum();
    let data_dir = state.store.data_dir();
    Ok(Json(Info {
        version: VERSION.to_owned(),
        git_sha: env!("MAILROOM_GIT_SHA").to_owned(),
        smtp: SmtpInfo {
            addr: state.config.smtp_bind.to_string(),
            auth: state.smtp.auth.is_some(),
            tls: match state.config.smtp_tls {
                SmtpTls::None => TlsMode::None,
                SmtpTls::Starttls => TlsMode::Starttls,
                SmtpTls::Implicit => TlsMode::Implicit,
            },
        },
        http: HttpInfo {
            addr: ctx.http_addr.to_string(),
        },
        data_dir: data_dir.display().to_string(),
        inbox_count: u32::try_from(inboxes.len()).unwrap_or(u32::MAX),
        message_count,
        db_bytes: db_bytes(data_dir).await,
        relay: state.relay.as_ref().map(crate::relay::Relay::info),
        token_required: ctx.access.token_required(),
    }))
}

/// The size of the files directly in the data dir: the database and its WAL.
async fn db_bytes(dir: &Path) -> u64 {
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else {
        return 0;
    };
    let mut total = 0;
    while let Ok(Some(entry)) = entries.next_entry().await {
        if let Ok(meta) = entry.metadata().await
            && meta.is_file()
        {
            total += meta.len();
        }
    }
    total
}

/// Every inbox, sorted by name.
#[utoipa::path(
    get,
    path = "/api/inboxes",
    tag = "inboxes",
    responses(
        (status = 200, description = "All inboxes", body = InboxList),
        (status = "default", description = "An error", body = ErrorBody),
    )
)]
pub async fn inboxes(State(ctx): State<Ctx>) -> Result<Json<InboxList>, Failure> {
    let items = ctx.state.store.inboxes().await?;
    Ok(Json(InboxList { items }))
}

/// Exchanges the token for the UI's HttpOnly session cookie.
#[utoipa::path(
    post,
    path = "/api/session",
    tag = "server",
    request_body = SessionRequest,
    security(()),
    responses(
        (status = 204, description = "Signed in; the response sets the session cookie"),
        (status = 401, description = "The token is wrong", body = ErrorBody),
        (status = "default", description = "An error", body = ErrorBody),
    )
)]
pub async fn sign_in(
    State(ctx): State<Ctx>,
    JsonBody(request): JsonBody<SessionRequest>,
) -> Result<Response, Failure> {
    if !ctx.access.accepts(request.token.trim()) {
        return Err(Failure::unauthorized());
    }
    let mut response = StatusCode::NO_CONTENT.into_response();
    if ctx.access.token_required() {
        let cookie = format!(
            "{COOKIE}={}; HttpOnly; SameSite=Strict; Path=/; Max-Age={SESSION_MAX_AGE}",
            request.token.trim()
        );
        let value = HeaderValue::from_str(&cookie).map_err(|_| {
            Failure::invalid_request(
                "The token has characters a cookie cannot hold.",
                Some("token"),
            )
        })?;
        response.headers_mut().insert(header::SET_COOKIE, value);
    }
    Ok(response)
}

/// Clears the session cookie.
#[utoipa::path(
    delete,
    path = "/api/session",
    tag = "server",
    responses(
        (status = 204, description = "Signed out"),
        (status = "default", description = "An error", body = ErrorBody),
    )
)]
pub async fn sign_out() -> Response {
    let cookie = format!("{COOKIE}=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0");
    let mut response = StatusCode::NO_CONTENT.into_response();
    if let Ok(value) = HeaderValue::from_str(&cookie) {
        response.headers_mut().insert(header::SET_COOKIE, value);
    }
    response
}

/// 200 while SQLite answers reads, 503 otherwise. Needs no token.
#[utoipa::path(
    get,
    path = "/healthz",
    tag = "server",
    security(()),
    responses(
        (status = 200, description = "Healthy", body = Health),
        (status = 503, description = "A storage read failed", body = Health),
    )
)]
pub async fn healthz(State(ctx): State<Ctx>) -> (StatusCode, Json<Health>) {
    let (status, health) = match ctx.state.store.inboxes().await {
        Ok(_) => (StatusCode::OK, HealthStatus::Ok),
        Err(error) => {
            tracing::warn!("health check read failed: {error}");
            (StatusCode::SERVICE_UNAVAILABLE, HealthStatus::Unavailable)
        }
    };
    let body = Health {
        status: health,
        version: VERSION.to_owned(),
    };
    (status, Json(body))
}

/// The generated OpenAPI 3.1 document.
#[utoipa::path(
    get,
    path = "/api/openapi.json",
    tag = "server",
    responses((status = 200, description = "The OpenAPI 3.1 document", content_type = "application/json"))
)]
pub async fn openapi() -> Response {
    static DOCUMENT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let body = DOCUMENT.get_or_init(super::openapi_json).clone();
    ([(header::CONTENT_TYPE, "application/json")], body).into_response()
}

/// Unknown paths under `/api`.
pub async fn not_found() -> Failure {
    Failure::not_found(
        "route",
        "No such API route. GET /api/openapi.json lists them.",
    )
}

/// A known path with another method.
pub async fn method_not_allowed() -> Failure {
    Failure::new(
        mailroom_api::ErrorCode::MethodNotAllowed,
        "This path does not take that method. GET /api/openapi.json lists the methods.",
    )
}
