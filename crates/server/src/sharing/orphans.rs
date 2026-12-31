//! Content that nobody has full access to any more.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_api::{AccessListId, OrphanedAccessList, Takeover, WorkspaceId};

use crate::AppState;
use crate::app_error::AppError;
use crate::auth::{Scoped, WorkspaceAdminSession};
use crate::error::Refusals;
use crate::http::{Body, PathParams};

#[derive(Debug, Deserialize)]
pub(crate) struct OrphanPath {
    access_list_id: AccessListId,
}

/// Lists the spaces and pages that nobody has full access to.
///
/// They have no title here, because an admin may not see what is in them. A space is also listed
/// when it has no pages.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/orphans",
    tag = "sharing",
    extensions(("x-audience" = json!("workspace_admin")), ("x-token" = json!("none"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    responses(
        (status = 200, description = "What can be taken over", body = OrphanedAccessList),
        Refusals,
    )
)]
pub(crate) async fn list_orphans(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<WorkspaceAdminSession>,
) -> Result<Json<OrphanedAccessList>, AppError> {
    Ok(Json(state.db().orphans(&scope).await?.into()))
}

/// Gives the caller full access to a space or a page that nobody has full access to.
///
/// It is written to the audit log, with the reason. `not_found` also when someone has full access
/// to it.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/orphans/{access_list_id}/takeover",
    tag = "sharing",
    extensions(
        ("x-audience" = json!("workspace_admin")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("share")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("access_list_id" = AccessListId, Path),
    ),
    request_body = Takeover,
    responses(
        (status = 204, description = "The caller has full access"),
        Refusals,
    )
)]
pub(crate) async fn take_over_orphan(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<WorkspaceAdminSession>,
    PathParams(OrphanPath { access_list_id }): PathParams<OrphanPath>,
    Body(body): Body<Takeover>,
) -> Result<StatusCode, AppError> {
    let db = state.db();
    db.take_over(&scope, access_list_id, &body.reason).await?;
    Ok(StatusCode::NO_CONTENT)
}
