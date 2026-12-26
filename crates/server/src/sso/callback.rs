//! Coming back from the provider.

use axum::extract::{RawQuery, State};
use axum::http::HeaderMap;
use axum::response::Response;
use zettel_api::ProviderKey;

use super::ProviderPath;
use crate::AppState;
use crate::app_error::AppError;
use crate::auth::PresentedSession;
use crate::http::{Client, PathParams};
use crate::stub::not_built;

/// Where the provider sends the browser back to.
///
/// Always answers with a redirect, whatever is wrong with the request, the provider or this server:
/// a person must not end on a page of JSON. It leads to where the attempt was meant to go, to
/// `/connect` with a question before an account is connected, or to `/login?sso=…` or
/// `/account/security?sso=…` with an `SsoFailure`.
// Nothing here may refuse a request before the handler runs, so what can be malformed is taken as
// it is.
#[utoipa::path(
    get,
    path = "/api/auth/sso/{provider}/callback",
    tag = "session",
    extensions(("x-audience" = json!("public"))),
    params(
        ("provider" = ProviderKey, Path),
        ("code" = Option<String>, Query, description = "From the provider, worth one sign-in"),
        ("state" = Option<String>, Query, description = "Names the attempt, and works only in the browser that began it"),
        ("error" = Option<String>, Query, description = "Why the provider sends nobody"),
        ("iss" = Option<String>, Query, description = "The provider's name for itself"),
    ),
    responses(
        (status = 303, description = "Back to a page of the app"),
    )
)]
pub(crate) async fn callback(
    State(_state): State<AppState>,
    _provider: Result<PathParams<ProviderPath>, AppError>,
    RawQuery(_query): RawQuery,
    // For the cookie of the attempt.
    _headers: HeaderMap,
    // The session that the new one replaces.
    PresentedSession(_replaced): PresentedSession,
    Client {
        ip: _ip,
        user_agent: _user_agent,
    }: Client,
) -> Result<Response, AppError> {
    Err(not_built())
}
