//! Invites for guests, to a single page. Only who has full access to the page sees them.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_api::{
    CopyableLink, CreatedInvite, Invite, InviteId, NewGuestInvite, PageId, WorkspaceId,
};

use crate::app_error::AppError;
use crate::auth::{FullMemberSession, Scoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::pages::PagePath;
use crate::stub::not_built;
use crate::{ApiError, AppState};

#[derive(Debug, Deserialize)]
pub(crate) struct GuestInvitePath {
    page_id: PageId,
    invite_id: InviteId,
}

/// Lists the invites to a page, newest first.
///
/// Accepted ones stay in the list for 30 days.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/guest-invites",
    tag = "sharing",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("none")),
        ("x-level" = json!("full")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    responses(
        (status = 200, description = "The invites", body = [Invite]),
        Refusals,
    )
)]
pub(crate) async fn list_guest_invites(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<FullMemberSession>,
    PathParams(PagePath { page_id: _page_id }): PathParams<PagePath>,
) -> Result<Json<Vec<Invite>>, AppError> {
    Err(not_built())
}

/// Makes an invite: a link that lets one person open a page, as a guest of the workspace.
///
/// It works for as long as the caller has full access to the page. `page_trashed`: the page is in
/// the trash.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/guest-invites",
    tag = "sharing",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("share")),
        ("x-level" = json!("full")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    request_body = NewGuestInvite,
    responses(
        (status = 201, description = "The invite, and its link, shown only now", body = CreatedInvite),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn create_guest_invite(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<FullMemberSession>,
    PathParams(PagePath { page_id: _page_id }): PathParams<PagePath>,
    Body(_body): Body<NewGuestInvite>,
) -> Result<(StatusCode, Json<CreatedInvite>), AppError> {
    Err(not_built())
}

/// Withdraws an invite to a page, so that its link stops working.
///
/// `not_found` also for an invite to another page or to the whole workspace.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/guest-invites/{invite_id}",
    tag = "sharing",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("share")),
        ("x-level" = json!("full")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("invite_id" = InviteId, Path),
    ),
    responses(
        (status = 204, description = "The invite is gone"),
        Refusals,
    )
)]
pub(crate) async fn revoke_guest_invite(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<FullMemberSession>,
    PathParams(GuestInvitePath {
        page_id: _page_id,
        invite_id: _invite_id,
    }): PathParams<GuestInvitePath>,
) -> Result<StatusCode, AppError> {
    Err(not_built())
}

/// Makes a new link for an invite to a page, because the old one cannot be shown again.
///
/// The old link stops working, the end date stays, and the invite counts as the caller's from now
/// on. `conflict`: it has been accepted or has expired. `not_found` also for an invite to another
/// page or to the whole workspace.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/guest-invites/{invite_id}/link",
    tag = "sharing",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("share")),
        ("x-level" = json!("full")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("invite_id" = InviteId, Path),
    ),
    responses(
        (status = 200, description = "The link, shown only now", body = CopyableLink),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn renew_guest_invite_link(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<FullMemberSession>,
    PathParams(GuestInvitePath {
        page_id: _page_id,
        invite_id: _invite_id,
    }): PathParams<GuestInvitePath>,
) -> Result<Json<CopyableLink>, AppError> {
    Err(not_built())
}
