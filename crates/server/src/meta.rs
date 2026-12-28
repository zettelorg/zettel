//! What the server says about itself.

use std::time::Duration;

use axum::Json;
use axum::extract::State;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use zettel_api::{Health, HealthStatus, Info, Offered};
use zettel_db::DbError;

use crate::app_error::AppError;
use crate::previews::LinkPreviews;
use crate::{ApiError, AppState, Embeds};

/// Upper bound on the probes' database query, so a hung database changes the
/// answer instead of holding it back.
const DB_TIMEOUT: Duration = Duration::from_secs(2);

/// The version of this build. A release is built with `ZETTEL_VERSION` from its git tag; the versions of
/// the crates say nothing.
pub const VERSION: &str = match option_env!("ZETTEL_VERSION") {
    Some(version) => version,
    None => "0.0.0-dev",
};

/// Whether whoever watches the server asks this. The answer is the same for everybody.
pub(crate) fn is_probe(path: &str) -> bool {
    matches!(path, "/api/health" | "/api/ready")
}

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(get_health))
        .routes(routes!(get_readiness))
        .routes(routes!(get_info))
}

/// Liveness probe.
///
/// Always 200 while the process can answer: a database outage is reported as
/// `degraded`, not as a failure, so an orchestrator using this
/// as a liveness check does not restart a healthy process for it.
#[utoipa::path(
    get,
    path = "/api/health",
    tag = "server",
    extensions(("x-audience" = json!("public"))),
    responses((status = 200, description = "The server is up; `status` says whether the database is", body = Health))
)]
pub(crate) async fn get_health(State(state): State<AppState>) -> Json<Health> {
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
    tag = "server",
    extensions(("x-audience" = json!("public"))),
    responses(
        (status = 200, description = "The server and its database answer", body = Health),
        (status = 503, response = ApiError),
    )
)]
pub(crate) async fn get_readiness(State(state): State<AppState>) -> Result<Json<Health>, AppError> {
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

/// Name and version of the running server, and what it offers.
#[utoipa::path(
    get,
    path = "/api/info",
    tag = "server",
    extensions(("x-audience" = json!("public"))),
    responses((status = 200, description = "Build metadata", body = Info))
)]
pub(crate) async fn get_info(State(state): State<AppState>) -> Json<Info> {
    let config = state.config();
    Json(Info {
        name: "zettel".to_owned(),
        version: VERSION.to_owned(),
        link_previews: match config.link_previews {
            LinkPreviews::On(_) => Offered::On,
            LinkPreviews::Off => Offered::Off,
        },
        embeds: match config.embeds {
            Embeds::On => Offered::On,
            Embeds::Off => Offered::Off,
        },
    })
}
