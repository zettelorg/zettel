//! Leaving for the provider.

use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use zettel_api::{ProviderKey, SsoRedirect, StartSso};

use super::ProviderPath;
use crate::app_error::AppError;
use crate::auth::{MaybeSession, SetCookie};
use crate::error::PublicRefusals;
use crate::http::{Body, Client, PathParams};
use crate::stub::not_built;
use crate::{ApiError, AppState};

/// Begins an attempt to sign in, and says where to send the browser. Its cookie belongs to this
/// attempt, which works once and for 10 minutes.
///
/// `not_found`: there is no such provider. `unavailable`: it does not answer. `bad_request`: the
/// browser opened this server under another address than `ZETTEL_PUBLIC_URL`, to which the provider
/// sends it back.
///
/// `invite`: `link_invalid`. `link`: `unauthenticated` if nobody is signed in, and `reauthenticate`
/// if the session is older than 15 minutes. `password_link`: `conflict` if passwords sign everybody
/// in anyway; then `rate_limited` and `invalid_credentials` as when signing in; and only after the
/// right password `conflict`, if the account is connected already.
#[utoipa::path(
    post,
    path = "/api/auth/sso/{provider}/start",
    tag = "session",
    extensions(("x-audience" = json!("public"))),
    params(
        ("provider" = ProviderKey, Path),
    ),
    request_body = StartSso,
    responses(
        (status = 200, description = "Where to send the browser", body = SsoRedirect),
        PublicRefusals,
        (status = 401, response = ApiError),
        (status = 403, response = ApiError),
        (status = 404, response = ApiError),
        (status = 409, response = ApiError),
        (status = 410, response = ApiError),
    )
)]
pub(crate) async fn start(
    State(_state): State<AppState>,
    MaybeSession(_session): MaybeSession,
    PathParams(ProviderPath {
        provider: _provider,
    }): PathParams<ProviderPath>,
    // For `Origin`.
    _headers: HeaderMap,
    Client {
        ip: _ip,
        user_agent: _user_agent,
    }: Client,
    Body(_body): Body<StartSso>,
) -> Result<(SetCookie, Json<SsoRedirect>), AppError> {
    Err(not_built())
}
