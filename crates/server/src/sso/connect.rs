//! `/api/auth/connect`: the question before an account is connected to somebody at the provider.
//!
//! A cookie names the question. It lasts for 10 minutes.

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use zettel_api::{ConfirmConnection, ConnectionId, ConnectionKind, PendingConnection};
use zettel_db::sso::{ConfirmedBy, HeldConnection, PendingSecret, SsoSession};
use zettel_db::{Refusal, SecretHash, SessionSecret};

use super::cookie;
use super::provider::SsoProviderState;
use crate::app_error::AppError;
use crate::auth::{HostCookie, MaybeSession, PresentedSession, SetCookie, random_bytes};
use crate::error::PublicRefusals;
use crate::http::{Body, Client};
use crate::{ApiError, AppState};

/// What this browser is asked to confirm: which person at the provider, and which account.
///
/// `not_found`: nothing, or it took too long.
#[utoipa::path(
    get,
    path = "/api/auth/connect",
    tag = "session",
    extensions(("x-audience" = json!("public"))),
    responses(
        (status = 200, description = "The question", body = PendingConnection),
        PublicRefusals,
        (status = 404, response = ApiError),
    )
)]
pub(crate) async fn get_pending_connection(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<PendingConnection>, AppError> {
    let question = Question::find(&state, &headers)?;
    let HeldConnection {
        id,
        kind,
        account_email,
        provider_email,
        replaces_unused,
    } = question.read(&state).await?;
    Ok(Json(PendingConnection {
        id,
        kind,
        provider: question.provider.config().name.clone(),
        provider_email,
        account_email,
        replaces_unused,
    }))
}

/// Says yes to connecting the account that this browser is asked about.
///
/// For `sign_in`, the browser is signed in to the account afterwards.
///
/// `not_found`: there is nothing to confirm, it took too long, or another tab has asked something else
/// since. `unauthenticated`: the session that asked has ended, or this is another one. `conflict`: one
/// of the two is connected already.
#[utoipa::path(
    post,
    path = "/api/auth/connect",
    tag = "session",
    extensions(("x-audience" = json!("public")), ("x-effect" = json!("change"))),
    request_body = ConfirmConnection,
    responses(
        (status = 204, description = "The account is connected"),
        PublicRefusals,
        (status = 401, response = ApiError),
        (status = 404, response = ApiError),
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn confirm_connection(
    State(state): State<AppState>,
    MaybeSession(session): MaybeSession,
    PresentedSession(replaced): PresentedSession,
    headers: HeaderMap,
    client: Client,
    Body(ConfirmConnection { id }): Body<ConfirmConnection>,
) -> Result<(SetCookie, Option<SetCookie>, StatusCode), AppError> {
    let question = Question::find(&state, &headers)?;
    let signed_in = match question.read(&state).await?.kind {
        ConnectionKind::Link => {
            let session = session.ok_or(Refusal::SIGN_IN_FIRST)?;
            let by = ConfirmedBy::Session(&session);
            question.confirm(&state, id, by).await?;
            None
        }
        ConnectionKind::SignIn => {
            let secret = SessionSecret::from_bytes(&random_bytes()?);
            let token = SecretHash::of(&secret);
            let by = ConfirmedBy::Password {
                rules: &question.provider.rules(),
                session: SsoSession {
                    new: client.new_session(&token),
                    logged_in_at: None,
                    replaces: replaced.as_ref(),
                },
            };
            question.confirm(&state, id, by).await?;
            Some(state.session_cookie().set(&secret))
        }
    };
    // What the provider's list knows about them counts for this account now.
    crate::scim::soon(&state);
    Ok((question.cookie.clear(), signed_in, StatusCode::NO_CONTENT))
}

/// Says no to connecting the account that this browser is asked about, and forgets the question.
///
/// Also succeeds when there is none.
#[utoipa::path(
    delete,
    path = "/api/auth/connect",
    tag = "session",
    extensions(("x-audience" = json!("public")), ("x-effect" = json!("change"))),
    responses(
        (status = 204, description = "Nothing was connected"),
        PublicRefusals,
    )
)]
pub(crate) async fn drop_connection(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<(Option<SetCookie>, StatusCode), AppError> {
    let cookie = cookie::of_question(&state);
    let question = cookie
        .as_ref()
        .and_then(|cookie| cookie::question(cookie, &headers));
    if let Some(question) = question {
        state.db().drop_connection(&question).await?;
    }
    let forgotten = cookie.as_ref().map(HostCookie::clear);
    Ok((forgotten, StatusCode::NO_CONTENT))
}

/// The question that this browser holds the secret of.
struct Question<'a> {
    provider: &'a SsoProviderState,
    cookie: HostCookie,
    secret: SecretHash<PendingSecret>,
}

impl<'a> Question<'a> {
    fn find(state: &'a AppState, headers: &HeaderMap) -> Result<Self, AppError> {
        let find = || {
            let cookie = cookie::of_question(state)?;
            Some(Self {
                provider: state.sso()?,
                secret: cookie::question(&cookie, headers)?,
                cookie,
            })
        };
        find().ok_or_else(|| Refusal::NOTHING_TO_CONFIRM.into())
    }

    async fn read(&self, state: &AppState) -> Result<HeldConnection, AppError> {
        let issuer = &self.provider.config().issuer;
        let held = state.db().pending_connection(&self.secret, issuer).await?;
        Ok(held.ok_or(Refusal::NOTHING_TO_CONFIRM)?)
    }

    /// Everything the answer rests on is looked at again there, under the account's lock.
    async fn confirm(
        &self,
        state: &AppState,
        id: ConnectionId,
        by: ConfirmedBy<'_>,
    ) -> Result<(), AppError> {
        let issuer = &self.provider.config().issuer;
        let db = state.db();
        Ok(db.confirm_connection(&self.secret, issuer, id, by).await?)
    }
}
