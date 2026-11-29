//! The HTTP server: the `/api` resources, SSE, MCP at `/mcp`, `/healthz` and the web app,
//! behind the access guard. Routes and their OpenAPI entries are declared together with utoipa-axum.

mod access;
mod api;
mod checks;
mod error;
mod events;
mod extract;
mod inboxes;
mod messages;
mod tagging;
mod web;

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::routing::any;
use tokio::net::TcpListener;
use tower_http::compression::CompressionLayer;
use utoipa::openapi::security::{ApiKey, ApiKeyValue, HttpAuthScheme, HttpBuilder, SecurityScheme};
use utoipa::openapi::{Info, OpenApi, SecurityRequirement};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

pub use access::Access;
pub use web::WebSource;

use crate::state::State;

/// What every handler reads: the shared state, the access rule, the bound address and where
/// the web files come from.
#[derive(Clone)]
pub struct Ctx {
    pub state: Arc<State>,
    pub access: Access,
    pub http_addr: SocketAddr,
    pub web: WebSource,
}

/// Binds `--http-bind` and serves until shutdown, letting open requests finish.
pub async fn serve(state: Arc<State>, access: Access) -> anyhow::Result<()> {
    let addr = state.config.http_bind;
    let listener = TcpListener::bind(addr)
        .await
        .map_err(|e| anyhow::anyhow!("HTTP cannot bind {addr}: {e}"))?;
    let http_addr = listener.local_addr()?;
    tracing::info!("HTTP listening on http://{http_addr}");
    let web = WebSource::new(state.config.web_dir.as_deref());
    let ctx = Ctx {
        state: Arc::clone(&state),
        access,
        http_addr,
        web,
    };
    axum::serve(listener, router(ctx))
        .with_graceful_shutdown(async move { state.shutdown.wait().await })
        .await?;
    Ok(())
}

/// The documented routes. [`router`] serves them and [`openapi_json`] describes them.
fn api_routes() -> OpenApiRouter<Ctx> {
    OpenApiRouter::new()
        .routes(routes!(api::info))
        .routes(routes!(api::inboxes))
        .routes(routes!(
            messages::search,
            messages::ingest,
            messages::patch,
            messages::delete_many
        ))
        .routes(routes!(messages::inbox_messages))
        .routes(routes!(messages::detail, messages::delete_one))
        .routes(routes!(messages::raw))
        .routes(routes!(messages::html))
        .routes(routes!(messages::part))
        .routes(routes!(
            inboxes::get,
            inboxes::patch,
            messages::delete_inbox
        ))
        .routes(routes!(tagging::tags))
        .routes(routes!(tagging::rules, tagging::put_rules))
        .routes(routes!(tagging::release))
        .routes(routes!(api::sign_in, api::sign_out))
        .routes(routes!(events::events))
        .routes(routes!(extract::links))
        .routes(routes!(extract::codes))
        .routes(routes!(extract::wait))
        .routes(routes!(extract::assert))
        .routes(routes!(checks::html_check))
        .routes(routes!(checks::link_check, checks::run_link_check))
        .routes(routes!(api::openapi))
        .routes(routes!(api::healthz))
}

/// The full app: documented routes, the JSON 404 under `/api`, the web app for the rest, and
/// the guard, body limit and compression around all of it.
pub fn router(ctx: Ctx) -> Router {
    let (routes, _) = api_routes().split_for_parts();
    routes
        .route_service("/mcp", crate::mcp::service(Arc::clone(&ctx.state)))
        .route("/api", any(api::not_found))
        .route("/api/{*rest}", any(api::not_found))
        .method_not_allowed_fallback(api::method_not_allowed)
        .fallback(web::serve)
        .layer(DefaultBodyLimit::max(error::JSON_LIMIT))
        .layer(axum::middleware::from_fn_with_state(
            ctx.access.clone(),
            access::guard,
        ))
        // Event streams and precompressed files pass through unchanged.
        .layer(CompressionLayer::new())
        .with_state(ctx)
}

/// The OpenAPI 3.1 document as `export-types` writes it, ending in a newline.
pub fn openapi_json() -> String {
    let (_, mut document) = api_routes().split_for_parts();
    describe(&mut document);
    let mut text = document
        .to_pretty_json()
        .expect("the OpenAPI document serializes");
    text.push('\n');
    text
}

fn describe(document: &mut OpenApi) {
    let mut info = Info::new("Mailroom API", env!("CARGO_PKG_VERSION"));
    info.description = Some(
        "Local mail testing. Generated from the route table in apps/server and the wire types in crates/api. \
         When the server has an access token, every path except /healthz and POST /api/session needs it \
         as a bearer token or the UI's session cookie."
            .into(),
    );
    document.info = info;
    let components = document.components.get_or_insert_with(Default::default);
    components.add_security_scheme(
        "bearer",
        SecurityScheme::Http(HttpBuilder::new().scheme(HttpAuthScheme::Bearer).build()),
    );
    components.add_security_scheme(
        "session",
        SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::new(access::COOKIE))),
    );
    for schema in event_schemas() {
        components.schemas.entry(schema.0).or_insert(schema.1);
    }
    document.security = Some(vec![
        SecurityRequirement::default(),
        SecurityRequirement::new("bearer", Vec::<String>::new()),
        SecurityRequirement::new("session", Vec::<String>::new()),
    ]);
}

type NamedSchema = (
    String,
    utoipa::openapi::RefOr<utoipa::openapi::schema::Schema>,
);

/// The `data` shapes of the live events, which no JSON route references.
fn event_schemas() -> Vec<NamedSchema> {
    use mailroom_api::events::{
        InboxCounts, InboxRef, MessageIds, MessageRef, MessageReleased, Resync,
    };
    use utoipa::ToSchema;

    fn named<T: ToSchema>() -> NamedSchema {
        (T::name().into_owned(), T::schema())
    }
    vec![
        named::<InboxRef>(),
        named::<InboxCounts>(),
        named::<MessageIds>(),
        named::<MessageRef>(),
        named::<MessageReleased>(),
        named::<Resync>(),
        named::<mailroom_api::MessageSummary>(),
        named::<mailroom_api::Address>(),
    ]
}
