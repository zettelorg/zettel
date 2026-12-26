//! `/api/auth/connect`: the question before an account is connected to somebody at the provider.
//!
//! A cookie names the question. It lasts for 10 minutes.

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use zettel_api::{ConfirmConnection, PendingConnection};

use crate::app_error::AppError;
use crate::auth::{MaybeSession, PresentedSession, SetCookie};
use crate::error::PublicRefusals;
use crate::http::{Body, Client};
use crate::stub::not_built;
use crate::{ApiError, AppState};

/// What this browser is asked to confirm: which person at the provider, and which account.
///
/// `not_found`: nothing, or it took too long.
#[utoipa::path(
    get,
    path = "/api/auth/connect",
    tag = "session",
    extensions(("x-audience" = json!("public"))),
    responses(
        (status = 200, description = "The question", body = PendingConnection),
        PublicRefusals,
        (status = 404, response = ApiError),
    )
)]
pub(crate) async fn pending_connection(
    State(_state): State<AppState>,
    _headers: HeaderMap,
) -> Result<Json<PendingConnection>, AppError> {
    Err(not_built())
}

/// Says yes. For `sign_in`, the browser is signed in to the account afterwards.
///
/// `not_found`: there is nothing to confirm, or it took too long. `unauthenticated`: the session that
/// asked has ended, or this is another one. `conflict`: one of the two is connected already, or
/// another email address was shown.
#[utoipa::path(
    post,
    path = "/api/auth/connect",
    tag = "session",
    extensions(("x-audience" = json!("public"))),
    request_body = ConfirmConnection,
    responses(
        (status = 204, description = "The account is connected"),
        PublicRefusals,
        (status = 401, response = ApiError),
        (status = 404, response = ApiError),
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn confirm_connection(
    State(_state): State<AppState>,
    MaybeSession(_session): MaybeSession,
    // The session that a new one replaces.
    PresentedSession(_replaced): PresentedSession,
    _headers: HeaderMap,
    Client {
        ip: _ip,
        user_agent: _user_agent,
    }: Client,
    Body(_body): Body<ConfirmConnection>,
) -> Result<(SetCookie, Option<SetCookie>, StatusCode), AppError> {
    Err(not_built())
}

/// Says no, and forgets the question. Also succeeds when there is none.
#[utoipa::path(
    delete,
    path = "/api/auth/connect",
    tag = "session",
    extensions(("x-audience" = json!("public"))),
    responses(
        (status = 204, description = "Nothing was connected"),
        PublicRefusals,
    )
)]
pub(crate) async fn drop_connection(
    State(_state): State<AppState>,
    _headers: HeaderMap,
) -> Result<(SetCookie, StatusCode), AppError> {
    Err(not_built())
}
