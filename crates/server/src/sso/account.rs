//! `/api/me/sign-in`: the ways into one's own account.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{AccountSignIn, ProviderKey};

use super::ProviderPath;
use crate::app_error::AppError;
use crate::auth::CurrentSession;
use crate::error::Refusals;
use crate::http::PathParams;
use crate::stub::not_built;
use crate::{ApiError, AppState};

/// Whether the account has a password, and which providers it is connected to.
#[utoipa::path(
    get,
    path = "/api/me/sign-in",
    tag = "me",
    extensions(("x-audience" = json!("session")), ("x-token" = json!("none"))),
    responses(
        (status = 200, description = "The ways into the account", body = AccountSignIn),
        Refusals,
    )
)]
pub(crate) async fn account_sign_in(
    State(_state): State<AppState>,
    CurrentSession(_session): CurrentSession,
) -> Result<Json<AccountSignIn>, AppError> {
    Err(not_built())
}

/// Disconnects the account from a provider.
///
/// Signs out every other session that began there. This one stays, without what the provider's
/// group gave. `reauthenticate`: this session is older than 15 minutes. `not_found`: the account is
/// not connected. `conflict`: there would be no way in left.
#[utoipa::path(
    delete,
    path = "/api/me/sign-in/{provider}",
    tag = "me",
    extensions(("x-audience" = json!("session")), ("x-token" = json!("none"))),
    params(
        ("provider" = ProviderKey, Path),
    ),
    responses(
        (status = 204, description = "The account is not connected any more"),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn disconnect(
    State(_state): State<AppState>,
    CurrentSession(_session): CurrentSession,
    PathParams(ProviderPath {
        provider: _provider,
    }): PathParams<ProviderPath>,
) -> Result<StatusCode, AppError> {
    Err(not_built())
}
