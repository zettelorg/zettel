//! From the credentials in a request to the person behind them.

use axum::extract::FromRequestParts;
use axum::http::{HeaderMap, header, request::Parts};
use zettel_db::{SecretHash, SessionPrincipal};

use super::cookie::session_secret;
use crate::AppState;
use crate::app_error::AppError;
use crate::http::client_info;

/// The session cookie, unless the request has an `Authorization` header. The cross-site rule lets
/// such a request pass, so if its cookie counted too, any junk header would switch that rule off.
fn session_cookie(headers: &HeaderMap, https: bool) -> Option<SecretHash> {
    if headers.contains_key(header::AUTHORIZATION) {
        return None;
    }
    session_secret(headers, https).map(SecretHash::of)
}

async fn session(parts: &Parts, state: &AppState) -> Result<Option<SessionPrincipal>, AppError> {
    let https = state.config().public_url.is_https();
    match session_cookie(&parts.headers, https) {
        Some(secret) => {
            let client = client_info(parts, &state.config().trusted_proxies);
            Ok(state.db().principal_by_session(&secret, client).await?)
        }
        None => Ok(None),
    }
}

/// The person at the browser, for public routes that answer differently to one who is signed in.
/// An API token is not a person, so with one this is `None`.
#[derive(Debug)]
pub(crate) struct MaybeSession(pub(crate) Option<SessionPrincipal>);

impl FromRequestParts<AppState> for MaybeSession {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        session(parts, state).await.map(Self)
    }
}

/// The person at the browser. Nobody signed in: 401.
#[derive(Debug)]
pub(crate) struct CurrentSession(pub(crate) SessionPrincipal);

impl FromRequestParts<AppState> for CurrentSession {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        session(parts, state)
            .await?
            .map(Self)
            .ok_or_else(AppError::unauthenticated)
    }
}
