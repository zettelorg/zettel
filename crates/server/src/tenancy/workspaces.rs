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
use crate::{ApiError, AppState};

#[derive(Debug, Deserialize)]
pub(crate) struct Confirm {
    pub(crate) confirm: WorkspaceSlug,
}

/// Creates a workspace, whose owner is whoever creates it.
///
/// `slug_taken`: another workspace has this address.
#[utoipa::path(
    post,
    path = "/api/workspaces",
    tag = "workspaces",
    extensions(
        ("x-audience" = json!("instance_admin")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("add")),
    ),
    request_body = NewWorkspace,
    responses(
        (status = 201, description = "The new workspace", body = WorkspaceSummary),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn create_workspace(
    State(state): State<AppState>,
    AsInstanceAdmin(admin): AsInstanceAdmin,
    Body(new): Body<NewWorkspace>,
) -> Result<(StatusCode, Json<WorkspaceSummary>), AppError> {
    let created = state.db().create_workspace(&admin, &new).await?;
    Ok((StatusCode::CREATED, Json(created)))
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
pub(crate) async fn get_workspace(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<AnyMember>,
) -> Result<Json<WorkspaceSummary>, AppError> {
    Ok(Json(state.db().workspace(&scope).await?))
}

/// Renames the workspace.
///
/// Its address stays the same.
#[utoipa::path(
    patch,
    path = "/api/workspaces/{workspace_id}",
    tag = "workspaces",
    extensions(
        ("x-audience" = json!("workspace_admin")),
        ("x-token" = json!("admin")),
        ("x-effect" = json!("change")),
    ),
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
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<WorkspaceAdmin>,
    Body(UpdateWorkspace { name }): Body<UpdateWorkspace>,
) -> Result<Json<WorkspaceSummary>, AppError> {
    Ok(Json(state.db().rename_workspace(&scope, &name).await?))
}

/// Deletes the workspace and everything in it, for good.
///
/// Nobody finds it from then on, and its address is free. Its text and files are erased within minutes.
///
/// `bad_request`: `confirm` is not the address of the workspace.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}",
    tag = "workspaces",
    extensions(
        ("x-audience" = json!("workspace_owner")),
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
pub(crate) async fn delete_workspace(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<WorkspaceOwnerSession>,
    Query(Confirm { confirm }): Query<Confirm>,
) -> Result<StatusCode, AppError> {
    state.db().delete_workspace(&scope, &confirm).await?;
    Ok(StatusCode::NO_CONTENT)
}
