//! Signing in and out.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{LoginRequest, Me};

use crate::app_error::AppError;
use crate::auth::{PresentedSession, SetCookie};
use crate::error::PublicRefusals;
use crate::http::{Body, Client};
use crate::stub::not_built;
use crate::{ApiError, AppState};

/// Signs in with a password.
///
/// An unknown address, a wrong password and a disabled account give the same
/// answer, `invalid_credentials`, after the same time. `password_sign_in_off`:
/// the password is right, but the account has to sign in through the provider.
#[utoipa::path(
    post,
    path = "/api/auth/login",
    tag = "session",
    extensions(("x-audience" = json!("public"))),
    request_body = LoginRequest,
    responses(
        (status = 200, description = "The signed-in account", body = Me),
        PublicRefusals,
        (status = 401, response = ApiError),
        (status = 403, response = ApiError),
    )
)]
pub(crate) async fn login(
    State(_state): State<AppState>,
    Client {
        ip: _ip,
        user_agent: _user_agent,
    }: Client,
    Body(_body): Body<LoginRequest>,
) -> Result<(SetCookie, Json<Me>), AppError> {
    Err(not_built())
}

/// Signs out. Also succeeds when nobody is signed in.
#[utoipa::path(
    post,
    path = "/api/auth/logout",
    tag = "session",
    extensions(("x-audience" = json!("public"))),
    responses(
        (status = 204, description = "The session has ended"),
        PublicRefusals,
    )
)]
pub(crate) async fn logout(
    State(_state): State<AppState>,
    PresentedSession(_secret): PresentedSession,
) -> Result<(SetCookie, StatusCode), AppError> {
    Err(not_built())
}
