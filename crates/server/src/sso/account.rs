//! `/api/me/sign-in`: the ways into one's own account.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{AccountSignIn, ProviderKey, ProviderLink};

use super::provider::provider;
use super::{ProviderPath, key};
use crate::app_error::AppError;
use crate::auth::CurrentSession;
use crate::error::Refusals;
use crate::http::PathParams;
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
pub(crate) async fn get_sign_in_settings(
    State(state): State<AppState>,
    CurrentSession(session): CurrentSession,
) -> Result<Json<AccountSignIn>, AppError> {
    let sso = state.sso();
    // Nobody is connected to a provider without a name.
    let issuer = sso.map_or("", |sso| sso.config().issuer.as_str());
    let policy = state.config().password_sign_in;
    let (password, link) = state.db().account_sign_in(&session, issuer, policy).await?;
    let mut providers = Vec::new();
    if let Some(sso) = sso {
        providers.push(ProviderLink {
            provider: key()?,
            name: sso.config().name.clone(),
            link,
        });
    }
    Ok(Json(AccountSignIn {
        password,
        providers,
    }))
}

/// Disconnects the account from a provider.
///
/// Takes away what the rules for the provider's groups gave: workspaces with everything in them that was the
/// person's own, places in groups, and the role of a server admin. `GET /api/me/sign-in` lists it before. Signs out
/// every other session that began there. This one stays.
///
/// `reauthenticate`: this session is older than 15 minutes. `not_found`: the account is not connected.
/// `conflict`: there would be no way in left. `last_owner`: a workspace would have no owner any more. Make
/// somebody else an owner there first.
#[utoipa::path(
    delete,
    path = "/api/me/sign-in/{provider}",
    tag = "me",
    extensions(
        ("x-audience" = json!("session")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("share")),
    ),
    params(
        ("provider" = ProviderKey, Path),
    ),
    responses(
        (status = 204, description = "The account is not connected any more"),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn disconnect_provider(
    State(state): State<AppState>,
    CurrentSession(session): CurrentSession,
    PathParams(ProviderPath { provider: key }): PathParams<ProviderPath>,
) -> Result<StatusCode, AppError> {
    let issuer = &provider(&state, &key)?.config().issuer;
    let policy = state.config().password_sign_in;
    let db = state.db();
    db.disconnect_identity(&session, issuer, policy).await?;
    Ok(StatusCode::NO_CONTENT)
}
