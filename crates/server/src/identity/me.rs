//! `/api/me`: one's own account.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_api::{ChangePassword, Me, SessionId, SessionInfo, UpdateProfile};

use crate::AppState;
use crate::app_error::AppError;
use crate::auth::CurrentSession;
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::stub::not_built;

#[derive(Debug, Deserialize)]
pub(crate) struct SessionPath {
    pub(crate) session_id: SessionId,
}

/// Changes the name other people see.
#[utoipa::path(
    patch,
    path = "/api/me",
    tag = "me",
    extensions(("x-audience" = json!("session")), ("x-token" = json!("none"))),
    request_body = UpdateProfile,
    responses(
        (status = 200, description = "The changed account", body = Me),
        Refusals,
    )
)]
pub(crate) async fn update_profile(
    State(_state): State<AppState>,
    CurrentSession(_session): CurrentSession,
    Body(_body): Body<UpdateProfile>,
) -> Result<Json<Me>, AppError> {
    Err(not_built())
}

/// Changes the password.
///
/// Signs out every other session and deletes open reset links.
/// `invalid_credentials`: the current password is wrong.
#[utoipa::path(
    put,
    path = "/api/me/password",
    tag = "me",
    extensions(("x-audience" = json!("session")), ("x-token" = json!("none"))),
    request_body = ChangePassword,
    responses(
        (status = 204, description = "The password has changed"),
        Refusals,
    )
)]
pub(crate) async fn change_password(
    State(_state): State<AppState>,
    CurrentSession(_session): CurrentSession,
    Body(_body): Body<ChangePassword>,
) -> Result<StatusCode, AppError> {
    Err(not_built())
}

/// Where the account is signed in, the most recently used first.
#[utoipa::path(
    get,
    path = "/api/me/sessions",
    tag = "me",
    extensions(("x-audience" = json!("session")), ("x-token" = json!("none"))),
    responses(
        (status = 200, description = "The sessions", body = [SessionInfo]),
        Refusals,
    )
)]
pub(crate) async fn sessions(
    State(_state): State<AppState>,
    CurrentSession(_session): CurrentSession,
) -> Result<Json<Vec<SessionInfo>>, AppError> {
    Err(not_built())
}

/// Signs out every session but this one.
#[utoipa::path(
    delete,
    path = "/api/me/sessions",
    tag = "me",
    extensions(("x-audience" = json!("session")), ("x-token" = json!("none"))),
    responses(
        (status = 204, description = "The other sessions have ended"),
        Refusals,
    )
)]
pub(crate) async fn end_other_sessions(
    State(_state): State<AppState>,
    CurrentSession(_session): CurrentSession,
) -> Result<StatusCode, AppError> {
    Err(not_built())
}

/// Signs out one session, which may be this one.
#[utoipa::path(
    delete,
    path = "/api/me/sessions/{session_id}",
    tag = "me",
    extensions(("x-audience" = json!("session")), ("x-token" = json!("none"))),
    params(
        ("session_id" = SessionId, Path),
    ),
    responses(
        (status = 204, description = "The session has ended"),
        Refusals,
    )
)]
pub(crate) async fn end_session(
    State(_state): State<AppState>,
    CurrentSession(_session): CurrentSession,
    PathParams(SessionPath {
        session_id: _session_id,
    }): PathParams<SessionPath>,
) -> Result<StatusCode, AppError> {
    Err(not_built())
}
