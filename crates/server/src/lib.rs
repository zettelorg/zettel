//! The HTTP server as a library, so integration tests and the `gen` binary can
//! build the exact router and OpenAPI document the `zettel` binary serves.

mod app_error;
pub mod error;
mod items;
mod routes;
mod spa;

pub use error::ApiError;

use std::time::Duration;

use axum::Router;
use sqlx::PgPool;
use sqlx::migrate::Migrator;
use sqlx::postgres::PgPoolOptions;
use tower_http::trace::TraceLayer;
use utoipa::OpenApi;
use utoipa_swagger_ui::SwaggerUi;
use zettel_api::ApiErrorBody;

/// Default listen address when `ZETTEL_BIND` is unset.
pub const DEFAULT_BIND: &str = "127.0.0.1:8080";

/// The SQL migrations in the workspace's top-level `migrations/`, embedded at
/// compile time. The `zettel` binary applies them on startup; the test harness
/// (`zettel-test-support`) applies the same folder to its template database.
pub static MIGRATOR: Migrator = sqlx::migrate!("../../migrations");

/// The OpenAPI document. Paths are listed here explicitly; schemas are pulled
/// in from the `body = ...` of each `#[utoipa::path]`. [`ApiErrorBody`] and
/// the [`ApiError`] response are registered explicitly because any `/api`
/// request can produce one (unknown paths do) whether or not a route lists
/// it. Routes that can fail reference it as
/// `(status = 404, response = ApiError)`.
///
/// Every schema here must have a ts-rs twin and vice versa:
/// `tests/wire_types.rs` enforces it. Building it needs no database, which
/// is what lets `gen` run anywhere.
#[derive(Debug, OpenApi)]
#[openapi(
    info(title = "zettel", description = "The HTTP API of the Zettel server."),
    paths(routes::health, routes::info, items::list_items, items::create_item),
    components(schemas(ApiErrorBody), responses(ApiError))
)]
pub struct ApiDoc;

/// Everything a handler can reach. Cheap to clone: the pool is an `Arc`.
#[derive(Debug, Clone)]
pub struct AppState {
    db: PgPool,
}

impl AppState {
    /// Wraps an already-connected (or lazily connecting) pool.
    #[must_use]
    pub fn new(db: PgPool) -> Self {
        Self { db }
    }

    /// The database pool.
    #[must_use]
    pub fn db(&self) -> &PgPool {
        &self.db
    }
}

/// Connects to `database_url` and applies every pending migration.
///
/// # Errors
///
/// Fails if the database is unreachable or a migration fails.
pub async fn connect_and_migrate(database_url: &str) -> anyhow::Result<PgPool> {
    use anyhow::Context as _;

    let pool = PgPoolOptions::new()
        // Fail requests fast while the database is down instead of queueing
        // them behind sqlx's 30 s default.
        .acquire_timeout(Duration::from_secs(5))
        .connect(database_url)
        .await
        .context("connecting to DATABASE_URL")?;
    MIGRATOR.run(&pool).await.context("applying migrations")?;
    Ok(pool)
}

/// Builds the full application router.
pub fn router(state: AppState) -> Router {
    Router::new()
        .nest("/api", routes::api())
        .merge(SwaggerUi::new("/api/docs").url("/api/openapi.json", ApiDoc::openapi()))
        // Everything outside /api is the single-page app (or a hint that it
        // was not embedded).
        .fallback(spa::serve)
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

/// Renders the OpenAPI document exactly as it is committed to
/// `api/openapi.json`: pretty-printed with a trailing newline, so diffs are
/// readable and byte-stable.
///
/// # Errors
///
/// Fails only if the document cannot be serialized, which is a build-time bug.
pub fn openapi_json() -> Result<String, serde_json::Error> {
    let mut json = serde_json::to_string_pretty(&ApiDoc::openapi())?;
    json.push('\n');
    Ok(json)
}
