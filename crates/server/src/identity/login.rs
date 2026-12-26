//! Signing in and out.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{EmailAddress, LoginRequest, Me, PasswordInput, UserId};
use zettel_db::{NewSession, Refusal, SecretHash, SessionSecret, VerifiedPassword};

use crate::app_error::AppError;
use crate::auth::{HashError, PresentedSession, SetCookie, random_bytes};
use crate::error::PublicRefusals;
use crate::http::{Body, Client};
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
    extensions(("x-audience" = json!("public")), ("x-effect" = json!("change"))),
    request_body = LoginRequest,
    responses(
        (status = 200, description = "The signed-in account", body = Me),
        PublicRefusals,
        (status = 401, response = ApiError),
        (status = 403, response = ApiError),
    )
)]
pub(crate) async fn start_session(
    State(state): State<AppState>,
    PresentedSession(replaces): PresentedSession,
    client: Client,
    Body(LoginRequest {
        email,
        password,
        kind,
    }): Body<LoginRequest>,
) -> Result<(SetCookie, Json<Me>), AppError> {
    let (user, password) = check_password(&state, &client, &email, password).await?;
    let secret = SessionSecret::from_bytes(&random_bytes()?);
    let token = SecretHash::of(&secret);
    let session = NewSession {
        kind,
        ..client.new_session(&token)
    };
    let policy = state.config().password_sign_in;
    let me = state
        .db()
        .start_session(user, &password, session, policy, replaces.as_ref())
        .await?;
    Ok((state.session_cookie().set(&secret), Json(me)))
}

/// Finds out whose password this is, and counts the attempt. It does not ask whether the account may
/// sign in with one: whoever acts on the answer does, once the account is locked.
///
/// Every failure is the same [`Refusal::WRONG_CREDENTIALS`] after the same work.
pub(crate) async fn check_password(
    state: &AppState,
    client: &Client,
    email: &EmailAddress,
    password: PasswordInput,
) -> Result<(UserId, VerifiedPassword), AppError> {
    // Counted before the check, so that many at once are not more than many in a row.
    let attempt = state.limits().login(client.ip, email)?;
    let (user, hash) = state.db().password_hash(email).await?.unzip();
    let verified = match state.hasher().verify(password, hash).await {
        Ok(verified) => verified,
        Err(busy @ HashError::Busy) => {
            // The password was not looked at, so nobody learns anything by trying again.
            attempt.does_not_count();
            return Err(busy.into());
        }
        Err(failed @ HashError::Failed(_)) => return Err(failed.into()),
    };
    let found = user.zip(verified).ok_or(Refusal::WRONG_CREDENTIALS)?;
    attempt.does_not_count();
    Ok(found)
}

/// Signs out.
///
/// Also succeeds when nobody is signed in.
#[utoipa::path(
    post,
    path = "/api/auth/logout",
    tag = "session",
    extensions(("x-audience" = json!("public")), ("x-effect" = json!("change"))),
    responses(
        (status = 204, description = "The session has ended"),
        PublicRefusals,
    )
)]
pub(crate) async fn end_current_session(
    State(state): State<AppState>,
    PresentedSession(secret): PresentedSession,
) -> Result<(SetCookie, StatusCode), AppError> {
    if let Some(secret) = secret {
        state.db().end_session(&secret).await?;
    }
    Ok((state.session_cookie().clear(), StatusCode::NO_CONTENT))
}
