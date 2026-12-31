//! A workspace's audit log.

use axum::Json;
use axum::extract::State;
use zettel_api::{AuditPage, PartOf, WorkspaceId};

use crate::AppState;
use crate::app_error::AppError;
use crate::auth::{Scoped, WorkspaceAdmin};
use crate::error::Refusals;
use crate::http::Query;

/// What was changed in the workspace, and by whom, newest first.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/audit",
    tag = "audit",
    extensions(("x-audience" = json!("workspace_admin")), ("x-token" = json!("admin"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
        PartOf<AuditPage>,
    ),
    responses(
        (status = 200, description = "One page of the log", body = AuditPage),
        Refusals,
    )
)]
pub(crate) async fn list_audit(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<WorkspaceAdmin>,
    Query(part): Query<PartOf<AuditPage>>,
) -> Result<Json<AuditPage>, AppError> {
    Ok(Json(state.db().audit(&scope, part).await?))
}
