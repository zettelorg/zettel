//! `/api/admin/workspaces`: every workspace on this server, for its admins.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_api::{AdminWorkspaceList, WorkspaceId, WorkspaceSlug};

use super::workspaces::Confirm;
use crate::AppState;
use crate::app_error::AppError;
use crate::auth::AsInstanceAdmin;
use crate::error::Refusals;
use crate::http::{PathParams, Query};

#[derive(Debug, Deserialize)]
pub(crate) struct AnyWorkspace {
    pub(crate) workspace_id: WorkspaceId,
}

/// Every workspace on this server, by name.
///
/// Who made it, how many people are in it and how much room its files take. Nothing of what is in it.
#[utoipa::path(
    get,
    path = "/api/admin/workspaces",
    tag = "admin",
    extensions(("x-audience" = json!("instance_admin")), ("x-token" = json!("none"))),
    responses(
        (status = 200, description = "The workspaces", body = AdminWorkspaceList),
        Refusals,
    )
)]
pub(crate) async fn list_all_workspaces(
    State(state): State<AppState>,
    AsInstanceAdmin(admin): AsInstanceAdmin,
) -> Result<Json<AdminWorkspaceList>, AppError> {
    Ok(Json(state.db().workspaces_for_admins(&admin).await?.into()))
}

/// Deletes any workspace of this server and everything in it, for good.
///
/// The same as when an owner of the workspace deletes it, and it is in the log of the server.
///
/// `bad_request`: `confirm` is not the address of the workspace.
#[utoipa::path(
    delete,
    path = "/api/admin/workspaces/{workspace_id}",
    tag = "admin",
    extensions(
        ("x-audience" = json!("instance_admin")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("destroy")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("confirm" = WorkspaceSlug, Query, description = "The address of the workspace"),
    ),
    responses(
        (status = 204, description = "The workspace is gone"),
        Refusals,
    )
)]
pub(crate) async fn delete_any_workspace(
    State(state): State<AppState>,
    AsInstanceAdmin(admin): AsInstanceAdmin,
    PathParams(AnyWorkspace { workspace_id }): PathParams<AnyWorkspace>,
    Query(Confirm { confirm }): Query<Confirm>,
) -> Result<StatusCode, AppError> {
    let db = state.db();
    db.delete_any_workspace(&admin, workspace_id, &confirm)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
