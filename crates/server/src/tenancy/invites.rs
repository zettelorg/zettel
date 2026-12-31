//! A workspace's invites, for its admins.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_api::{
    CopyableLink, CreatedInvite, InviteId, InviteList, InviteToken, NewInvite, SecretUrl,
    Timestamp, WorkspaceId,
};
use zettel_db::SecretHash;

use crate::app_error::AppError;
use crate::auth::{Scoped, WorkspaceAdmin, WorkspaceAdminSession, random_bytes};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::{ApiError, AppState};

#[derive(Debug, Deserialize)]
pub(crate) struct InvitePath {
    pub(crate) invite_id: InviteId,
}

/// A new secret for a link, and what the database keeps of it.
pub(crate) fn new_secret() -> Result<(InviteToken, SecretHash<InviteToken>), AppError> {
    let token = InviteToken::from_bytes(&random_bytes()?);
    let hash = SecretHash::of(&token);
    Ok((token, hash))
}

/// The link of an invite. The secret is after the `#`, which browsers do not send to any server.
pub(crate) fn link(state: &AppState, token: &InviteToken, expires_at: Timestamp) -> CopyableLink {
    let path = format!("/invite#{}", token.expose());
    CopyableLink {
        url: SecretUrl::new(state.config().public_url.link(&path)),
        expires_at,
    }
}

/// Invites to the workspace, newest first.
///
/// Those that were accepted or have expired stay in the list for 30 days.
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
        (status = 200, description = "The invites", body = InviteList),
        Refusals,
    )
)]
pub(crate) async fn list_invites(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<WorkspaceAdmin>,
) -> Result<Json<InviteList>, AppError> {
    Ok(Json(state.db().invites(&scope).await?.into()))
}

/// Makes an invite: a link that lets one person join.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/invites",
    tag = "invites",
    extensions(
        ("x-audience" = json!("workspace_admin")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("share")),
    ),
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
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<WorkspaceAdminSession>,
    Body(new): Body<NewInvite>,
) -> Result<(StatusCode, Json<CreatedInvite>), AppError> {
    let (token, hash) = new_secret()?;
    let invite = state.db().create_invite(&scope, &new, &hash).await?;
    let link = link(&state, &token, invite.expires_at);
    Ok((StatusCode::CREATED, Json(CreatedInvite { invite, link })))
}

/// Withdraws an invite, so that its link stops working.
///
/// `conflict`: it has been accepted, and whoever used it is a member now.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/invites/{invite_id}",
    tag = "invites",
    extensions(
        ("x-audience" = json!("workspace_admin")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("share")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("invite_id" = InviteId, Path),
    ),
    responses(
        (status = 204, description = "The invite is gone"),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn revoke_invite(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<WorkspaceAdminSession>,
    PathParams(InvitePath { invite_id }): PathParams<InvitePath>,
) -> Result<StatusCode, AppError> {
    state.db().revoke_invite(&scope, invite_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Makes a new link for an invite, because the old one cannot be shown again.
///
/// The old link stops working, the end date stays, and the invite counts as the
/// caller's from now on. `conflict`: it has been accepted or has expired.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/invites/{invite_id}/link",
    tag = "invites",
    extensions(
        ("x-audience" = json!("workspace_admin")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("share")),
    ),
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
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<WorkspaceAdminSession>,
    PathParams(InvitePath { invite_id }): PathParams<InvitePath>,
) -> Result<Json<CopyableLink>, AppError> {
    let (token, hash) = new_secret()?;
    let db = state.db();
    let expires_at = db.renew_invite_link(&scope, invite_id, &hash).await?;
    Ok(Json(link(&state, &token, expires_at)))
}
