//! JSON API handlers, mounted under `/api`.

use std::time::Duration;

use axum::extract::{OriginalUri, State};
use axum::routing::get;
use axum::{Json, Router};
use zettel_api::{Health, HealthStatus, Info};

use crate::{ApiError, AppState, items};

/// Upper bound on the health check's database probe, so a hung database
/// degrades the health answer instead of hanging it.
const HEALTH_DB_TIMEOUT: Duration = Duration::from_secs(2);

/// Routes relative to `/api`. Unknown API paths get a JSON 404 instead of
/// falling through to the SPA, so a typo in a client URL is not answered with
/// HTML.
pub(crate) fn api() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/info", get(info))
        .route("/items", get(items::list_items).post(items::create_item))
        .fallback(no_such_route)
}

/// `/api` fallback: a typed `not_found` error naming the path.
/// `OriginalUri`, not `Uri`: inside `nest("/api", ..)` the latter has the
/// prefix stripped.
async fn no_such_route(OriginalUri(uri): OriginalUri) -> ApiError {
    ApiError::not_found(format!("no such API route: {}", uri.path()))
}

/// Liveness probe.
///
/// Always 200 while the process can answer: a database outage is reported as
/// `degraded`, not as a failure, so an orchestrator using this
/// as a liveness check does not restart a healthy process for it.
#[utoipa::path(
    get,
    path = "/api/health",
    tag = "meta",
    responses((status = 200, description = "The server is up; `status` says whether the database is", body = Health))
)]
pub(crate) async fn health(State(state): State<AppState>) -> Json<Health> {
    let probe = tokio::time::timeout(
        HEALTH_DB_TIMEOUT,
        sqlx::query("SELECT 1").execute(state.db()),
    )
    .await;
    let status = match probe {
        Ok(Ok(_)) => HealthStatus::Ok,
        Ok(Err(error)) => {
            tracing::warn!(%error, "health: database probe failed");
            HealthStatus::Degraded
        }
        Err(_elapsed) => {
            tracing::warn!(timeout = ?HEALTH_DB_TIMEOUT, "health: database probe timed out");
            HealthStatus::Degraded
        }
    };
    Json(Health { status })
}

/// Name and version of the running server.
#[utoipa::path(
    get,
    path = "/api/info",
    tag = "meta",
    responses((status = 200, description = "Build metadata", body = Info))
)]
pub(crate) async fn info() -> Json<Info> {
    Json(Info {
        name: "zettel".to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
    })
}
