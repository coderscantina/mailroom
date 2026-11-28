//! The HTTP server: the `/api` router, SSE, the embedded web app and `/healthz`. Milestone 03
//! owns this module. Until then every path is a JSON 404.

use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::http::StatusCode;
use mailroom_api::{ApiError, ErrorBody, ErrorCode};
use tokio::net::TcpListener;

use crate::state::State;

/// Binds `--http-bind` and serves until shutdown, letting open requests finish.
pub async fn serve(state: Arc<State>) -> anyhow::Result<()> {
    let addr = state.config.http_bind;
    let listener = TcpListener::bind(addr)
        .await
        .map_err(|e| anyhow::anyhow!("HTTP cannot bind {addr}: {e}"))?;
    tracing::info!("HTTP listening on http://{}", listener.local_addr()?);
    let app = Router::new().fallback(not_found);
    axum::serve(listener, app)
        .with_graceful_shutdown(async move { state.shutdown.wait().await })
        .await?;
    Ok(())
}

async fn not_found() -> (StatusCode, Json<ErrorBody>) {
    let error = ApiError::new(ErrorCode::NotFound, "No such route.")
        .with_details(serde_json::json!({ "resource": "route" }));
    (StatusCode::NOT_FOUND, Json(ErrorBody { error }))
}
