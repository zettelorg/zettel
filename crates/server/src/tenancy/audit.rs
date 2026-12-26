//! A workspace's audit log.

use axum::Json;
use axum::extract::State;
use zettel_api::{AuditEntryId, AuditPage, WorkspaceId};

use crate::AppState;
use crate::app_error::AppError;
use crate::auth::{Scoped, WorkspaceAdmin};
use crate::error::Refusals;
use crate::http::{Before, Query};
use crate::stub::not_built;

/// What was changed in the workspace, and by whom, newest first, 100 at a time.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/audit",
    tag = "audit",
    extensions(("x-audience" = json!("workspace_admin")), ("x-token" = json!("admin"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("before" = Option<AuditEntryId>, Query, description = "The `next` of the page before this one; left out for the first page"),
    ),
    responses(
        (status = 200, description = "One page of the log", body = AuditPage),
        Refusals,
    )
)]
pub(crate) async fn audit(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<WorkspaceAdmin>,
    Query(Before { before: _before }): Query<Before>,
) -> Result<Json<AuditPage>, AppError> {
    Err(not_built())
}
