//! What the holder of an invite link can do.

use axum::Json;
use axum::extract::State;
use zettel_api::{AcceptInvite, InvitePreview, InviteTokenInput, WorkspaceSummary};

use crate::app_error::AppError;
use crate::auth::{MaybeSession, SetCookie};
use crate::error::PublicRefusals;
use crate::http::{Body, Client};
use crate::stub::not_built;
use crate::{ApiError, AppState};

/// What an invite link leads to, before accepting it.
///
/// `link_invalid`: the invite is unknown, used, expired or withdrawn, or its
/// creator could not make it any more.
#[utoipa::path(
    post,
    path = "/api/auth/invites/preview",
    tag = "invites",
    extensions(("x-audience" = json!("public"))),
    request_body = InviteTokenInput,
    responses(
        (status = 200, description = "The invite", body = InvitePreview),
        PublicRefusals,
        (status = 410, response = ApiError),
    )
)]
pub(crate) async fn preview_invite(
    State(_state): State<AppState>,
    MaybeSession(_viewer): MaybeSession,
    Body(_body): Body<InviteTokenInput>,
) -> Result<Json<InvitePreview>, AppError> {
    Err(not_built())
}

/// Joins a workspace, as the signed-in account or as a new one, which is then
/// signed in.
///
/// `link_invalid`: as for the preview. `email_taken`: sign in with that account
/// instead. `conflict`: already a member. `unauthenticated`: nobody is signed
/// in; an API token does not count. `password_sign_in_off`: new accounts are made
/// through the provider, not with a password.
#[utoipa::path(
    post,
    path = "/api/auth/invites/accept",
    tag = "invites",
    extensions(("x-audience" = json!("public"))),
    request_body = AcceptInvite,
    responses(
        (status = 200, description = "The joined workspace", body = WorkspaceSummary),
        PublicRefusals,
        (status = 401, response = ApiError),
        (status = 403, response = ApiError),
        (status = 409, response = ApiError),
        (status = 410, response = ApiError),
    )
)]
pub(crate) async fn accept_invite(
    State(_state): State<AppState>,
    MaybeSession(_viewer): MaybeSession,
    Client {
        ip: _ip,
        user_agent: _user_agent,
    }: Client,
    Body(_body): Body<AcceptInvite>,
) -> Result<(Option<SetCookie>, Json<WorkspaceSummary>), AppError> {
    // Whatever is refused about a new account was sent under this name.
    Err(not_built().within("account.with"))
}
