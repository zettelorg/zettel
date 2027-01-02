//! `/api/me`: one's own account.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_api::{AccountDeletion, ChangePassword, Me, SessionId, SessionList, UpdateProfile};
use zettel_db::{Refusal, SecretHash, SessionSecret};

use crate::app_error::AppError;
use crate::auth::{CurrentSession, SetCookie, random_bytes};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::{ApiError, AppState};

#[derive(Debug, Deserialize)]
pub(crate) struct SessionPath {
    pub(crate) session_id: SessionId,
}

/// Changes the name other people see.
#[utoipa::path(
    patch,
    path = "/api/me",
    tag = "me",
    extensions(
        ("x-audience" = json!("session")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("change")),
    ),
    request_body = UpdateProfile,
    responses(
        (status = 200, description = "The changed account", body = Me),
        Refusals,
    )
)]
pub(crate) async fn change_profile(
    State(state): State<AppState>,
    CurrentSession(session): CurrentSession,
    Body(profile): Body<UpdateProfile>,
) -> Result<Json<Me>, AppError> {
    let name = &profile.display_name;
    Ok(Json(state.db().update_profile(&session, name).await?))
}

/// What becomes of your workspaces if you delete your account now.
#[utoipa::path(
    get,
    path = "/api/me/deletion",
    tag = "me",
    extensions(("x-audience" = json!("session")), ("x-token" = json!("none"))),
    responses(
        (status = 200, description = "Each workspace that you are in", body = AccountDeletion),
        Refusals,
    )
)]
pub(crate) async fn get_own_deletion(
    State(state): State<AppState>,
    CurrentSession(session): CurrentSession,
) -> Result<Json<AccountDeletion>, AppError> {
    Ok(Json(state.db().own_deletion(&session).await?))
}

/// Deletes your account, for good.
///
/// Every session, API token and public link of it ends at once, and so does its connection to a sign-in provider. Its email
/// address can have a new account. What you wrote in shared spaces stays, and is by a deleted person from then on. Your
/// private pages go to the trash, but for those that you shared with somebody, and are gone for good after 30 days, as is a
/// workspace that nobody else is in.
///
/// `reauthenticate`: this session is older than 15 minutes. `last_owner`: you are the only owner of a workspace that others
/// are in. Make somebody else an owner there first. `last_admin`: this server would have no admin.
#[utoipa::path(
    delete,
    path = "/api/me",
    tag = "me",
    extensions(
        ("x-audience" = json!("session")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("destroy")),
    ),
    responses(
        (status = 204, description = "The account is deleted"),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn delete_own_account(
    State(state): State<AppState>,
    CurrentSession(session): CurrentSession,
) -> Result<StatusCode, AppError> {
    state.db().delete_own_account(&session).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Changes the password.
///
/// Signs out every other session and deletes open reset links. This session goes
/// on under another id and with a new cookie.
/// `invalid_credentials`: the current password is wrong.
#[utoipa::path(
    put,
    path = "/api/me/password",
    tag = "me",
    extensions(
        ("x-audience" = json!("session")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("change")),
    ),
    request_body = ChangePassword,
    responses(
        (status = 204, description = "The password has changed"),
        Refusals,
    )
)]
pub(crate) async fn change_password(
    State(state): State<AppState>,
    CurrentSession(session): CurrentSession,
    Body(ChangePassword { current, new }): Body<ChangePassword>,
) -> Result<(SetCookie, StatusCode), AppError> {
    let attempt = state.limits().own_password(session.user_id())?;
    // Also when the hasher is too busy. Otherwise somebody with a stolen session could keep it busy, and
    // hold up every sign-in, without using up anything.
    let hash = state.db().own_password_hash(&session).await?;
    let verified = state.hasher().verify(current, hash).await?;
    let verified = verified.ok_or(Refusal::WRONG_CURRENT_PASSWORD)?;
    attempt.does_not_count();
    let new = state.hasher().hash(new).await?;
    let secret = SessionSecret::from_bytes(&random_bytes()?);
    state
        .db()
        .change_password(&session, &verified, &new, &SecretHash::of(&secret))
        .await?;
    Ok((state.session_cookie().set(&secret), StatusCode::NO_CONTENT))
}

/// Where the account is signed in, the most recently used first.
#[utoipa::path(
    get,
    path = "/api/me/sessions",
    tag = "me",
    extensions(("x-audience" = json!("session")), ("x-token" = json!("none"))),
    responses(
        (status = 200, description = "The sessions", body = SessionList),
        Refusals,
    )
)]
pub(crate) async fn list_sessions(
    State(state): State<AppState>,
    CurrentSession(session): CurrentSession,
) -> Result<Json<SessionList>, AppError> {
    Ok(Json(state.db().sessions(&session).await?.into()))
}

/// Signs out every session but this one.
#[utoipa::path(
    delete,
    path = "/api/me/sessions",
    tag = "me",
    extensions(
        ("x-audience" = json!("session")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("change")),
    ),
    responses(
        (status = 204, description = "The other sessions have ended"),
        Refusals,
    )
)]
pub(crate) async fn end_other_sessions(
    State(state): State<AppState>,
    CurrentSession(session): CurrentSession,
) -> Result<StatusCode, AppError> {
    state.db().end_other_sessions(&session).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Signs out one session, which may be this one.
#[utoipa::path(
    delete,
    path = "/api/me/sessions/{session_id}",
    tag = "me",
    extensions(
        ("x-audience" = json!("session")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("change")),
    ),
    params(
        ("session_id" = SessionId, Path),
    ),
    responses(
        (status = 204, description = "The session has ended"),
        Refusals,
    )
)]
pub(crate) async fn end_session(
    State(state): State<AppState>,
    CurrentSession(session): CurrentSession,
    PathParams(SessionPath { session_id }): PathParams<SessionPath>,
) -> Result<StatusCode, AppError> {
    state.db().end_own_session(&session, session_id).await?;
    Ok(StatusCode::NO_CONTENT)
}
