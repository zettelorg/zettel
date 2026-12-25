//! What the server says about itself.

use std::time::Duration;

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use utoipa::OpenApi;
use zettel_api::{Health, HealthStatus, Info};
use zettel_db::DbError;

use crate::app_error::AppError;
use crate::{ApiError, AppState};

/// Upper bound on the probes' database query, so a hung database changes the
/// answer instead of holding it back.
const DB_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, OpenApi)]
#[openapi(paths(health, ready, info))]
pub(crate) struct Doc;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/ready", get(ready))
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
    let status = match probe(&state).await {
        Ok(()) => HealthStatus::Ok,
        Err(error) => {
            tracing::warn!(error = ?anyhow::Error::from(error), "health: database probe failed");
            HealthStatus::Degraded
        }
    };
    Json(Health { status })
}

/// Readiness probe: whether requests can be served now.
///
/// 503 while the database does not answer, so that a proxy sends requests
/// elsewhere, or holds them back, until it does.
#[utoipa::path(
    get,
    path = "/api/ready",
    tag = "meta",
    extensions(("x-audience" = json!("public"))),
    responses(
        (status = 200, description = "The server and its database answer", body = Health),
        (status = 503, response = ApiError),
    )
)]
pub(crate) async fn ready(State(state): State<AppState>) -> Result<Json<Health>, AppError> {
    probe(&state).await?;
    Ok(Json(Health {
        status: HealthStatus::Ok,
    }))
}

/// Asks the database for an answer within [`DB_TIMEOUT`].
async fn probe(state: &AppState) -> Result<(), DbError> {
    tokio::time::timeout(DB_TIMEOUT, state.db().ping())
        .await
        .unwrap_or_else(|elapsed| Err(DbError::Unavailable(elapsed.into())))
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
