//! The people in a workspace.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_api::{Member, UpdateMember, UserId, WorkspaceId};

use crate::app_error::AppError;
use crate::auth::{AnyMemberSession, FullMember, Scoped, WorkspaceAdmin};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::stub::not_built;
use crate::{ApiError, AppState};

#[derive(Debug, Deserialize)]
pub(crate) struct MemberPath {
    pub(crate) user_id: UserId,
}

/// The people in the workspace, by name.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/members",
    tag = "members",
    extensions(("x-audience" = json!("full_member")), ("x-token" = json!("read"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    responses(
        (status = 200, description = "The members", body = [Member]),
        Refusals,
    )
)]
pub(crate) async fn members(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<FullMember>,
) -> Result<Json<Vec<Member>>, AppError> {
    Err(not_built())
}

/// Changes a member's role.
///
/// Only an owner at a browser can appoint or demote an owner (`forbidden`),
/// except that an admin may appoint one when no owner's account is enabled.
/// `last_owner`: no owner would be left.
#[utoipa::path(
    patch,
    path = "/api/workspaces/{workspace_id}/members/{user_id}",
    tag = "members",
    extensions(("x-audience" = json!("workspace_admin")), ("x-token" = json!("admin"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("user_id" = UserId, Path),
    ),
    request_body = UpdateMember,
    responses(
        (status = 200, description = "The changed member", body = Member),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn change_role(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<WorkspaceAdmin>,
    PathParams(MemberPath { user_id: _user_id }): PathParams<MemberPath>,
    Body(_body): Body<UpdateMember>,
) -> Result<Json<Member>, AppError> {
    Err(not_built())
}

/// Removes a member, or leaves the workspace.
///
/// Everyone may remove themselves. Removing someone else needs an admin, and
/// removing an owner needs an owner (`forbidden`). `last_owner`: no owner would
/// be left.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/members/{user_id}",
    tag = "members",
    extensions(("x-audience" = json!("member")), ("x-token" = json!("none"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("user_id" = UserId, Path),
    ),
    responses(
        (status = 204, description = "The member is gone"),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn remove_member(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<AnyMemberSession>,
    PathParams(MemberPath { user_id: _user_id }): PathParams<MemberPath>,
) -> Result<StatusCode, AppError> {
    Err(not_built())
}
