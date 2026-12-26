//! Choosing a new password with a reset link.

use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::ResetPassword;

use crate::app_error::AppError;
use crate::error::PublicRefusals;
use crate::http::Body;
use crate::stub::not_built;
use crate::{ApiError, AppState};

/// Sets a new password with the token from a reset link.
///
/// Signs the account out everywhere, deletes its API tokens and disconnects it
/// from its sign-in provider. `link_invalid`: the token is unknown, used or
/// expired, or the account is disabled.
#[utoipa::path(
    post,
    path = "/api/auth/password-reset",
    tag = "session",
    extensions(("x-audience" = json!("public"))),
    request_body = ResetPassword,
    responses(
        (status = 204, description = "The password has changed"),
        PublicRefusals,
        (status = 410, response = ApiError),
    )
)]
pub(crate) async fn reset_password(
    State(_state): State<AppState>,
    Body(_body): Body<ResetPassword>,
) -> Result<StatusCode, AppError> {
    Err(not_built())
}
