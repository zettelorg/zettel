//! Groups of members.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_api::{Group, GroupId, GroupInput, GroupList, RemovedFromGroup, UserId, WorkspaceId};

use crate::app_error::AppError;
use crate::auth::{FullMember, Scoped, WorkspaceAdmin};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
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
        (status = 200, description = "The groups", body = GroupList),
        Refusals,
    )
)]
pub(crate) async fn list_groups(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMember>,
) -> Result<Json<GroupList>, AppError> {
    Ok(Json(state.db().groups(&scope).await?.into()))
}

/// Creates an empty group.
///
/// `conflict`: a group with this name exists, whatever its case (`field` is
/// `name`), or the workspace has 200 groups, which is the most.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/groups",
    tag = "groups",
    extensions(
        ("x-audience" = json!("workspace_admin")),
        ("x-token" = json!("admin")),
        ("x-effect" = json!("add")),
    ),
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
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<WorkspaceAdmin>,
    Body(GroupInput { name }): Body<GroupInput>,
) -> Result<(StatusCode, Json<Group>), AppError> {
    let group = state.db().create_group(&scope, &name).await?;
    Ok((StatusCode::CREATED, Json(group)))
}

/// Renames a group.
///
/// `conflict`: another group has this name, whatever its case (`field` is `name`), or the sign-in
/// provider fills this one, so that nobody can rename it here.
#[utoipa::path(
    patch,
    path = "/api/workspaces/{workspace_id}/groups/{group_id}",
    tag = "groups",
    extensions(
        ("x-audience" = json!("workspace_admin")),
        ("x-token" = json!("admin")),
        ("x-effect" = json!("change")),
    ),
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
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<WorkspaceAdmin>,
    PathParams(GroupPath { group_id }): PathParams<GroupPath>,
    Body(GroupInput { name }): Body<GroupInput>,
) -> Result<Json<Group>, AppError> {
    let group = state.db().rename_group(&scope, group_id, &name).await?;
    Ok(Json(group))
}

/// Deletes a group, and with it the access it gave.
///
/// `conflict`: the sign-in provider fills it. That ends with the rule, which is in the settings of the server or was set
/// by an admin of the server in the browser.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/groups/{group_id}",
    tag = "groups",
    extensions(
        ("x-audience" = json!("workspace_admin")),
        ("x-token" = json!("admin")),
        ("x-effect" = json!("destroy")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("group_id" = GroupId, Path),
    ),
    responses(
        (status = 204, description = "The group is gone"),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn delete_group(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<WorkspaceAdmin>,
    PathParams(GroupPath { group_id }): PathParams<GroupPath>,
) -> Result<StatusCode, AppError> {
    state.db().delete_group(&scope, group_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Puts a member of the workspace in a group, which gives them everything that is shared with it.
///
/// Also succeeds when they are in it.
///
/// `conflict`: the sign-in provider fills the group. People get into it there.
#[utoipa::path(
    put,
    path = "/api/workspaces/{workspace_id}/groups/{group_id}/members/{user_id}",
    tag = "groups",
    extensions(
        ("x-audience" = json!("workspace_admin")),
        ("x-token" = json!("admin")),
        ("x-effect" = json!("share")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("group_id" = GroupId, Path),
        ("user_id" = UserId, Path),
    ),
    responses(
        (status = 200, description = "The group with the member in it", body = Group),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn add_group_member(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<WorkspaceAdmin>,
    PathParams(GroupMemberPath { group_id, user_id }): PathParams<GroupMemberPath>,
) -> Result<Json<Group>, AppError> {
    let group = state.db().add_group_member(&scope, group_id, user_id);
    Ok(Json(group.await?))
}

/// Takes someone out of a group, so that they lose everything that is shared only with the group.
///
/// Also succeeds when they are not in it, but not for somebody who is not in the workspace.
///
/// If the sign-in provider fills the group, whoever is still in its group there comes back when they next sign in
/// through it, or within minutes if the server asks it again. Take them out there first.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/groups/{group_id}/members/{user_id}",
    tag = "groups",
    extensions(
        ("x-audience" = json!("workspace_admin")),
        ("x-token" = json!("admin")),
        ("x-effect" = json!("share")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("group_id" = GroupId, Path),
        ("user_id" = UserId, Path),
    ),
    responses(
        (status = 200, description = "The member is not in the group", body = RemovedFromGroup),
        Refusals,
    )
)]
pub(crate) async fn remove_group_member(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<WorkspaceAdmin>,
    PathParams(GroupMemberPath { group_id, user_id }): PathParams<GroupMemberPath>,
) -> Result<Json<RemovedFromGroup>, AppError> {
    let db = state.db();
    let afterwards = db.remove_group_member(&scope, group_id, user_id).await?;
    Ok(Json(RemovedFromGroup { afterwards }))
}
