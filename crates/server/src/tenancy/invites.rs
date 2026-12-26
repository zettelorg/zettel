//! A workspace's invites, for its admins.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_api::{CopyableLink, CreatedInvite, Invite, InviteId, NewInvite, WorkspaceId};

use crate::app_error::AppError;
use crate::auth::{Scoped, WorkspaceAdmin, WorkspaceAdminSession};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::stub::not_built;
use crate::{ApiError, AppState};

#[derive(Debug, Deserialize)]
pub(crate) struct InvitePath {
    pub(crate) invite_id: InviteId,
}

/// Invites to the workspace, newest first. Accepted ones stay in the list for
/// 30 days.
///
/// Invites to a single page are not listed here.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/invites",
    tag = "invites",
    extensions(("x-audience" = json!("workspace_admin")), ("x-token" = json!("admin"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    responses(
        (status = 200, description = "The invites", body = [Invite]),
        Refusals,
    )
)]
pub(crate) async fn invites(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<WorkspaceAdmin>,
) -> Result<Json<Vec<Invite>>, AppError> {
    Err(not_built())
}

/// Makes an invite: a link that lets one person join.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/invites",
    tag = "invites",
    extensions(("x-audience" = json!("workspace_admin")), ("x-token" = json!("none"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    request_body = NewInvite,
    responses(
        (status = 201, description = "The invite, and its link, shown only now", body = CreatedInvite),
        Refusals,
    )
)]
pub(crate) async fn create_invite(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<WorkspaceAdminSession>,
    Body(_body): Body<NewInvite>,
) -> Result<(StatusCode, Json<CreatedInvite>), AppError> {
    Err(not_built())
}

/// Withdraws an invite. Its link stops working.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/invites/{invite_id}",
    tag = "invites",
    extensions(("x-audience" = json!("workspace_admin")), ("x-token" = json!("none"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("invite_id" = InviteId, Path),
    ),
    responses(
        (status = 204, description = "The invite is gone"),
        Refusals,
    )
)]
pub(crate) async fn revoke_invite(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<WorkspaceAdminSession>,
    PathParams(InvitePath {
        invite_id: _invite_id,
    }): PathParams<InvitePath>,
) -> Result<StatusCode, AppError> {
    Err(not_built())
}

/// Makes a new link for an invite, because the old one cannot be shown again.
///
/// The old link stops working, the end date stays, and the invite counts as the
/// caller's from now on. `conflict`: it has been accepted or has expired.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/invites/{invite_id}/link",
    tag = "invites",
    extensions(("x-audience" = json!("workspace_admin")), ("x-token" = json!("none"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("invite_id" = InviteId, Path),
    ),
    responses(
        (status = 200, description = "The link, shown only now", body = CopyableLink),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn renew_invite_link(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<WorkspaceAdminSession>,
    PathParams(InvitePath {
        invite_id: _invite_id,
    }): PathParams<InvitePath>,
) -> Result<Json<CopyableLink>, AppError> {
    Err(not_built())
}
