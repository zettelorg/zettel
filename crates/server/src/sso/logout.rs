//! The provider says that somebody signed out there.

use std::fmt;

use axum::Form;
use axum::extract::State;
use axum::extract::rejection::FormRejection;
use axum::http::StatusCode;
use serde::Deserialize;
use utoipa::ToSchema;
use zettel_api::ProviderKey;

use super::ProviderPath;
use crate::app_error::AppError;
use crate::error::PublicRefusals;
use crate::http::PathParams;
use crate::stub::not_built;
use crate::{ApiError, AppState};

/// What the standard makes a provider send ("OpenID Connect Back-Channel Logout"). It is not one of
/// the API's own types, and the UI never sends it.
#[derive(Deserialize, ToSchema)]
pub(crate) struct LogoutForm {
    /// Signed by the provider.
    #[serde(rename = "logout_token")]
    _logout_token: String,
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
    extensions(("x-audience" = json!("provider"))),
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
pub(crate) async fn provider_logout(
    State(_state): State<AppState>,
    PathParams(ProviderPath {
        provider: _provider,
    }): PathParams<ProviderPath>,
    _form: Result<Form<LogoutForm>, FormRejection>,
) -> Result<StatusCode, AppError> {
    Err(not_built())
}
