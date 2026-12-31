//! The people in a workspace.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_api::{Member, MemberList, UpdateMember, UserId, WorkspaceId};

use crate::app_error::AppError;
use crate::auth::{AnyMemberSession, FullMember, Scoped, WorkspaceAdmin};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::{ApiError, AppState};

#[derive(Debug, Deserialize)]
pub(crate) struct MemberPath {
    pub(crate) user_id: UserId,
}

/// Lists the people in this workspace by name, each with the `user_id` that others take.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/members",
    tag = "members",
    extensions(("x-audience" = json!("full_member")), ("x-token" = json!("read"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    responses(
        (status = 200, description = "The members", body = MemberList),
        Refusals,
    )
)]
pub(crate) async fn list_members(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMember>,
) -> Result<Json<MemberList>, AppError> {
    Ok(Json(state.db().members(&scope).await?.into()))
}

/// Changes a member's role; an `admin` manages people, groups, spaces and settings.
///
/// Only an owner at a browser can appoint or demote an owner (`forbidden`),
/// except that an admin may appoint one when no owner's account is enabled.
/// `last_owner`: no owner would be left.
#[utoipa::path(
    patch,
    path = "/api/workspaces/{workspace_id}/members/{user_id}",
    tag = "members",
    extensions(
        ("x-audience" = json!("workspace_admin")),
        ("x-token" = json!("admin")),
        ("x-effect" = json!("share")),
    ),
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
pub(crate) async fn change_member_role(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<WorkspaceAdmin>,
    PathParams(MemberPath { user_id }): PathParams<MemberPath>,
    Body(UpdateMember { role }): Body<UpdateMember>,
) -> Result<Json<Member>, AppError> {
    let changed = state.db().change_role(&scope, user_id, role).await?;
    Ok(Json(changed))
}

/// Removes a member, or leaves the workspace.
///
/// Everyone may remove themselves. Removing someone else needs an admin, and
/// removing an owner needs an owner (`forbidden`). `last_owner`: no owner would
/// be left.
///
/// It does not last for somebody whom a group of the sign-in provider brings into
/// the workspace (`ZETTEL_OIDC_WORKSPACES`, or a rule that an admin of the server set
/// in the browser): they join again at their next sign-in there, or within minutes if
/// the server asks the provider again. Take them out of the group first, or disable
/// the account.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/members/{user_id}",
    tag = "members",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("share")),
    ),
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
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<AnyMemberSession>,
    PathParams(MemberPath { user_id }): PathParams<MemberPath>,
) -> Result<StatusCode, AppError> {
    state.db().remove_member(&scope, user_id).await?;
    Ok(StatusCode::NO_CONTENT)
}
