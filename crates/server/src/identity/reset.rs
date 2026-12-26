//! Choosing a new password with a reset link.

use axum::Json;
use axum::extract::State;
use zettel_api::{PasswordResetDone, ResetPassword};
use zettel_db::{Refusal, SecretHash};

use crate::app_error::AppError;
use crate::error::PublicRefusals;
use crate::http::{Body, Named};
use crate::{ApiError, AppState};

/// Sets a new password with the token from a reset link.
///
/// Signs the account out everywhere, deletes its API tokens and the open invites
/// it made, and disconnects it from its sign-in provider. Signs nobody in, and a
/// disabled account stays disabled, which the answer says. `link_invalid`: the token is unknown, used or
/// expired, or whoever made it is no admin any more.
#[utoipa::path(
    post,
    path = "/api/auth/password-reset",
    tag = "session",
    extensions(("x-audience" = json!("public")), ("x-effect" = json!("share"))),
    request_body = ResetPassword,
    responses(
        (status = 200, description = "The password has changed, and the account's sessions, API tokens and open invites are gone", body = PasswordResetDone),
        PublicRefusals,
        (status = 410, response = ApiError),
    )
)]
pub(crate) async fn reset_password(
    State(state): State<AppState>,
    Named(change): Named,
    Body(ResetPassword { token, password }): Body<ResetPassword>,
) -> Result<Json<PasswordResetDone>, AppError> {
    let token = SecretHash::of(&token);
    // Before the password is hashed, so that a made-up link costs nothing.
    if !state.db().reset_link_valid(&token).await? {
        return Err(Refusal::LINK_INVALID.into());
    }
    let new = state.hasher().hash(password).await?;
    let account = state.db().reset_password(&token, &new, change).await?;
    Ok(Json(PasswordResetDone { account }))
}
