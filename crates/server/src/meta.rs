//! What the server says about itself.

use std::time::Duration;

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use utoipa::OpenApi;
use zettel_api::{Health, HealthStatus, Info};

use crate::AppState;

/// Upper bound on the health check's database probe, so a hung database
/// degrades the health answer instead of hanging it.
const HEALTH_DB_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, OpenApi)]
#[openapi(paths(health, info))]
pub(crate) struct Doc;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/info", get(info))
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
    extensions(("x-audience" = json!("public"))),
    responses((status = 200, description = "The server is up; `status` says whether the database is", body = Health))
)]
pub(crate) async fn health(State(state): State<AppState>) -> Json<Health> {
    let probe = tokio::time::timeout(HEALTH_DB_TIMEOUT, state.db().ping()).await;
    let status = match probe {
        Ok(Ok(())) => HealthStatus::Ok,
        Ok(Err(error)) => {
            tracing::warn!(error = ?anyhow::Error::from(error), "health: database probe failed");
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
    extensions(("x-audience" = json!("public"))),
    responses((status = 200, description = "Build metadata", body = Info))
)]
pub(crate) async fn info() -> Json<Info> {
    Json(Info {
        name: "zettel".to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
    })
}
