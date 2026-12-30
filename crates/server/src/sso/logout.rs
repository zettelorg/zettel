//! The provider says that somebody signed out there.

use std::fmt;

use axum::Form;
use axum::extract::State;
use axum::extract::rejection::FormRejection;
use axum::http::StatusCode;
use serde::Deserialize;
use utoipa::ToSchema;
use zettel_api::{ApiErrorCode, ProviderKey};
use zettel_oidc::{Error, Logout};

use super::ProviderPath;
use super::logouts;
use super::provider::{SsoProviderState, provider};
use crate::app_error::AppError;
use crate::error::PublicRefusals;
use crate::http::PathParams;
use crate::{ApiError, AppState};

/// The one field of what a provider sends.
const LOGOUT_TOKEN: &str = "logout_token";

/// What the standard makes a provider send ("OpenID Connect Back-Channel Logout"). It is not one of
/// the API's own types, and the UI never sends it.
#[derive(Deserialize, ToSchema)]
pub(crate) struct LogoutForm {
    /// Signed by the provider.
    logout_token: String,
}

impl fmt::Debug for LogoutForm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LogoutForm(..)")
    }
}

/// Ends the sessions that the provider's token names.
///
/// The provider's server calls this, not a browser. It proves itself with the signed token alone, so
/// cookies are not looked at. `bad_request`: the token does not hold. `not_found`: there is no such
/// provider. `unavailable`: the provider's keys cannot be read now, so it should try again.
#[utoipa::path(
    post,
    path = "/api/auth/sso/{provider}/logout",
    tag = "session",
    extensions(("x-audience" = json!("provider")), ("x-effect" = json!("change"))),
    params(
        ("provider" = ProviderKey, Path),
    ),
    request_body(content = inline(LogoutForm), content_type = "application/x-www-form-urlencoded"),
    responses(
        (status = 204, description = "The sessions have ended"),
        PublicRefusals,
        (status = 404, response = ApiError),
    )
)]
pub(crate) async fn end_provider_sessions(
    State(state): State<AppState>,
    PathParams(ProviderPath { provider: key }): PathParams<ProviderPath>,
    form: Result<Form<LogoutForm>, FormRejection>,
) -> Result<StatusCode, AppError> {
    let provider = provider(&state, &key)?;
    let Form(LogoutForm { logout_token }) =
        form.map_err(|rejection| AppError::bad_request(LOGOUT_TOKEN, rejection.body_text()))?;
    let Logout {
        ended, issued_at, ..
    } = verified(provider, &logout_token).await?;
    let issuer = &provider.config().issuer;
    let ended = logouts::ended(&ended);
    let count = state
        .db()
        .end_provider_sessions(issuer, ended, issued_at)
        .await?;
    tracing::info!(count, "the provider ended sessions");
    Ok(StatusCode::NO_CONTENT)
}

/// Reads the token, and remembers what it says for sign-ins that are under way.
async fn verified(provider: &SsoProviderState, token: &str) -> Result<Logout, AppError> {
    let logout = provider.client().logout(token).await.map_err(|error| {
        tracing::warn!(%error, "a logout of the provider was refused");
        match error {
            Error::Unavailable(_) => AppError::refused(
                ApiErrorCode::Unavailable,
                "the token cannot be checked now, send it again",
            ),
            Error::Refused(_) | Error::Invalid(_) => {
                AppError::bad_request(LOGOUT_TOKEN, "the logout token is not valid")
            }
        }
    })?;
    provider.logouts.add(logout.clone());
    Ok(logout)
}
