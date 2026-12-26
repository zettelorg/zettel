//! Groups of members.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_api::{Group, GroupId, GroupInput, UserId, WorkspaceId};

use crate::app_error::AppError;
use crate::auth::{FullMember, Scoped, WorkspaceAdmin};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::stub::not_built;
use crate::{ApiError, AppState};

#[derive(Debug, Deserialize)]
pub(crate) struct GroupPath {
    pub(crate) group_id: GroupId,
}

#[derive(Debug, Deserialize)]
pub(crate) struct GroupMemberPath {
    pub(crate) group_id: GroupId,
    pub(crate) user_id: UserId,
}

/// The groups of the workspace, by name.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/groups",
    tag = "groups",
    extensions(("x-audience" = json!("full_member")), ("x-token" = json!("read"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    responses(
        (status = 200, description = "The groups", body = [Group]),
        Refusals,
    )
)]
pub(crate) async fn groups(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<FullMember>,
) -> Result<Json<Vec<Group>>, AppError> {
    Err(not_built())
}

/// Creates an empty group.
///
/// `conflict`: a group with this name exists, whatever its case.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/groups",
    tag = "groups",
    extensions(("x-audience" = json!("workspace_admin")), ("x-token" = json!("admin"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    request_body = GroupInput,
    responses(
        (status = 201, description = "The new group", body = Group),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn create_group(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<WorkspaceAdmin>,
    Body(_body): Body<GroupInput>,
) -> Result<(StatusCode, Json<Group>), AppError> {
    Err(not_built())
}

/// Renames a group.
///
/// `conflict`: another group has this name, whatever its case.
#[utoipa::path(
    patch,
    path = "/api/workspaces/{workspace_id}/groups/{group_id}",
    tag = "groups",
    extensions(("x-audience" = json!("workspace_admin")), ("x-token" = json!("admin"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("group_id" = GroupId, Path),
    ),
    request_body = GroupInput,
    responses(
        (status = 200, description = "The renamed group", body = Group),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn rename_group(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<WorkspaceAdmin>,
    PathParams(GroupPath {
        group_id: _group_id,
    }): PathParams<GroupPath>,
    Body(_body): Body<GroupInput>,
) -> Result<Json<Group>, AppError> {
    Err(not_built())
}

/// Deletes a group, and with it the access it gave.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/groups/{group_id}",
    tag = "groups",
    extensions(("x-audience" = json!("workspace_admin")), ("x-token" = json!("admin"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("group_id" = GroupId, Path),
    ),
    responses(
        (status = 204, description = "The group is gone"),
        Refusals,
    )
)]
pub(crate) async fn delete_group(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<WorkspaceAdmin>,
    PathParams(GroupPath {
        group_id: _group_id,
    }): PathParams<GroupPath>,
) -> Result<StatusCode, AppError> {
    Err(not_built())
}

/// Puts a member of the workspace in a group. Also succeeds when they are in
/// it.
#[utoipa::path(
    put,
    path = "/api/workspaces/{workspace_id}/groups/{group_id}/members/{user_id}",
    tag = "groups",
    extensions(("x-audience" = json!("workspace_admin")), ("x-token" = json!("admin"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("group_id" = GroupId, Path),
        ("user_id" = UserId, Path),
    ),
    responses(
        (status = 204, description = "The member is in the group"),
        Refusals,
    )
)]
pub(crate) async fn add_group_member(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<WorkspaceAdmin>,
    PathParams(GroupMemberPath {
        group_id: _group_id,
        user_id: _user_id,
    }): PathParams<GroupMemberPath>,
) -> Result<StatusCode, AppError> {
    Err(not_built())
}

/// Takes someone out of a group. Also succeeds when they are not in it.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/groups/{group_id}/members/{user_id}",
    tag = "groups",
    extensions(("x-audience" = json!("workspace_admin")), ("x-token" = json!("admin"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("group_id" = GroupId, Path),
        ("user_id" = UserId, Path),
    ),
    responses(
        (status = 204, description = "The member is not in the group"),
        Refusals,
    )
)]
pub(crate) async fn remove_group_member(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<WorkspaceAdmin>,
    PathParams(GroupMemberPath {
        group_id: _group_id,
        user_id: _user_id,
    }): PathParams<GroupMemberPath>,
) -> Result<StatusCode, AppError> {
    Err(not_built())
}
