//! What the holder of an invite link can do.

use axum::Json;
use axum::extract::State;
use zettel_api::{
    AcceptInvite, InvitePreview, InviteTokenInput, InviteeAccount, NewInvitee, WorkspaceSummary,
};
use zettel_db::{Invitee, NewAccount, Refusal, SecretHash, SessionSecret};

use crate::app_error::AppError;
use crate::auth::{MaybeSession, SetCookie, random_bytes};
use crate::error::PublicRefusals;
use crate::http::{Body, Client, Named};
use crate::sso::policy::new_password_account_allowed;
use crate::{ApiError, AppState};

/// What an invite link leads to, before accepting it.
///
/// Of an invite to a single page it tells that it is one, and not which page.
///
/// `link_invalid`: the invite is unknown, used, expired or withdrawn, or its
/// creator could not make it any more.
#[utoipa::path(
    post,
    path = "/api/auth/invites/preview",
    tag = "invites",
    extensions(("x-audience" = json!("public")), ("x-effect" = json!("read"))),
    request_body = InviteTokenInput,
    responses(
        (status = 200, description = "The invite", body = InvitePreview),
        PublicRefusals,
        (status = 410, response = ApiError),
    )
)]
pub(crate) async fn preview_invite(
    State(state): State<AppState>,
    MaybeSession(viewer): MaybeSession,
    Body(InviteTokenInput { token }): Body<InviteTokenInput>,
) -> Result<Json<InvitePreview>, AppError> {
    let token = SecretHash::of(&token);
    let invite = state.db().preview_invite(&token, viewer.as_ref()).await?;
    Ok(Json(invite))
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
    extensions(("x-audience" = json!("public")), ("x-effect" = json!("share"))),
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
    State(state): State<AppState>,
    MaybeSession(viewer): MaybeSession,
    client: Client,
    Named(change): Named,
    Body(AcceptInvite { token, account }): Body<AcceptInvite>,
) -> Result<(Option<SetCookie>, Json<WorkspaceSummary>), AppError> {
    let token = SecretHash::of(&token);
    match account {
        InviteeAccount::Current => {
            let viewer = viewer.ok_or(Refusal::SIGN_IN_FIRST)?;
            let invitee = Invitee::Current(&viewer);
            let joined = state.db().accept_invite(&token, invitee).await?;
            Ok((None, Json(joined)))
        }
        InviteeAccount::New(NewInvitee {
            email,
            display_name,
            password,
        }) => {
            new_password_account_allowed(&state)?;
            // Hashing is slow, so a made-up link must not get that far.
            state.db().preview_invite(&token, None).await?;
            let password_hash = state.hasher().hash(password).await?;
            let secret = SessionSecret::from_bytes(&random_bytes()?);
            let session = SecretHash::of(&secret);
            let invitee = Invitee::New {
                account: NewAccount {
                    email: &email,
                    display_name: &display_name,
                    password_hash: &password_hash,
                },
                session: client.new_session(&session),
                change,
            };
            let joined = state.db().accept_invite(&token, invitee).await;
            // The database says `email`, and this is where the client sent it.
            let joined = joined.map_err(|error| AppError::from(error).within("account.with"))?;
            Ok((Some(state.session_cookie().set(&secret)), Json(joined)))
        }
    }
}
