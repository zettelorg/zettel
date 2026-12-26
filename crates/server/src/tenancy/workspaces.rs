//! Workspaces themselves.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_api::{NewWorkspace, UpdateWorkspace, WorkspaceId, WorkspaceSlug, WorkspaceSummary};

use crate::app_error::AppError;
use crate::auth::{AnyMember, AsInstanceAdmin, Scoped, WorkspaceAdmin, WorkspaceOwnerSession};
use crate::error::Refusals;
use crate::http::{Body, Query};
use crate::stub::not_built;
use crate::{ApiError, AppState};

#[derive(Debug, Deserialize)]
pub(crate) struct Confirm {
    pub(crate) confirm: WorkspaceSlug,
}

/// Creates a workspace. Whoever creates it is its owner.
///
/// `slug_taken`: another workspace has this address.
#[utoipa::path(
    post,
    path = "/api/workspaces",
    tag = "workspaces",
    extensions(("x-audience" = json!("instance_admin")), ("x-token" = json!("none"))),
    request_body = NewWorkspace,
    responses(
        (status = 201, description = "The new workspace", body = WorkspaceSummary),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn create_workspace(
    State(_state): State<AppState>,
    AsInstanceAdmin(_admin): AsInstanceAdmin,
    Body(_body): Body<NewWorkspace>,
) -> Result<(StatusCode, Json<WorkspaceSummary>), AppError> {
    Err(not_built())
}

/// The workspace, and the caller's role in it.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}",
    tag = "workspaces",
    extensions(("x-audience" = json!("member")), ("x-token" = json!("read"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    responses(
        (status = 200, description = "The workspace", body = WorkspaceSummary),
        Refusals,
    )
)]
pub(crate) async fn workspace(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<AnyMember>,
) -> Result<Json<WorkspaceSummary>, AppError> {
    Err(not_built())
}

/// Renames the workspace. Its address stays the same.
#[utoipa::path(
    patch,
    path = "/api/workspaces/{workspace_id}",
    tag = "workspaces",
    extensions(("x-audience" = json!("workspace_admin")), ("x-token" = json!("admin"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    request_body = UpdateWorkspace,
    responses(
        (status = 200, description = "The renamed workspace", body = WorkspaceSummary),
        Refusals,
    )
)]
pub(crate) async fn rename_workspace(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<WorkspaceAdmin>,
    Body(_body): Body<UpdateWorkspace>,
) -> Result<Json<WorkspaceSummary>, AppError> {
    Err(not_built())
}

/// Deletes the workspace and everything in it, for good.
///
/// `bad_request`: `confirm` is not the address of the workspace.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}",
    tag = "workspaces",
    extensions(("x-audience" = json!("workspace_owner")), ("x-token" = json!("none"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("confirm" = WorkspaceSlug, Query, description = "The address of the workspace"),
    ),
    responses(
        (status = 204, description = "The workspace is gone"),
        Refusals,
    )
)]
pub(crate) async fn delete_workspace(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<WorkspaceOwnerSession>,
    Query(Confirm { confirm: _confirm }): Query<Confirm>,
) -> Result<StatusCode, AppError> {
    Err(not_built())
}
