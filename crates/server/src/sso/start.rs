//! Leaving for the provider.

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, header};
use zettel_api::{
    ApiErrorCode, AppSignInPurpose, PasswordSignIn, ProviderKey, SsoRedirect, StartSso,
};
use zettel_db::sso::{AttemptState, NewPurpose};
use zettel_db::{Refusal, SecretHash, SessionPrincipal};
use zettel_oidc::{AnyLogin, AttemptSecret, Authorization, FreshLogin, Login, MaxAge};

use super::provider::{SsoProviderState, provider};
use super::{ProviderPath, cookie};
use crate::app_error::AppError;
use crate::auth::{MaybeSession, SetCookie};
use crate::error::PublicRefusals;
use crate::http::{Body, Client, PathParams};
use crate::identity::check_password;
use crate::{ApiError, AppState};

/// How old the login at the provider may be where a new one is needed.
pub(super) const FRESH: MaxAge = MaxAge::THIRTY_SECONDS;

/// Begins an attempt to sign in, and says where to send the browser.
///
/// Its cookie belongs to this attempt, which works once and for 10 minutes.
///
/// `not_found`: there is no such provider. `unavailable`: it does not answer. `bad_request`: the
/// browser opened this server under another address than `ZETTEL_PUBLIC_URL`, to which the provider
/// sends it back.
///
/// `invite`: `link_invalid`. `link`: `unauthenticated` if nobody is signed in, and `reauthenticate`
/// if the session is older than 15 minutes. `password_link`: `conflict` if passwords sign everybody
/// in anyway; then `rate_limited` and `invalid_credentials` as when signing in; and only after the
/// right password `conflict`, if the account is connected already. `app`: the browser does this for the
/// desktop app on its computer, is asked at `/app-sign-in/question` whether to let it in, and is signed in to
/// nothing itself.
#[utoipa::path(
    post,
    path = "/api/auth/sso/{provider}/start",
    tag = "session",
    extensions(("x-audience" = json!("public")), ("x-effect" = json!("change"))),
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
pub(crate) async fn start_sso_sign_in(
    State(state): State<AppState>,
    MaybeSession(session): MaybeSession,
    PathParams(ProviderPath { provider: key }): PathParams<ProviderPath>,
    headers: HeaderMap,
    client: Client,
    Body(body): Body<StartSso>,
) -> Result<(SetCookie, Json<SsoRedirect>), AppError> {
    let provider = provider(&state, &key)?;
    require_own_address(&state, &headers)?;
    let start = Start {
        state: &state,
        provider,
    };
    match body {
        StartSso::SignIn { return_to } => {
            start.leave(AnyLogin, NewPurpose::SignIn(&return_to)).await
        }
        StartSso::Again { return_to } => {
            start
                .leave(FreshLogin(FRESH), NewPurpose::Again(&return_to))
                .await
        }
        StartSso::Link => {
            let session: SessionPrincipal = session.ok_or(Refusal::SIGN_IN_FIRST)?;
            start
                .leave(FreshLogin(FRESH), NewPurpose::Link(&session))
                .await
        }
        StartSso::PasswordLink { email, password } => {
            require_password_is_off(&state)?;
            let (user, password) = check_password(&state, &client, &email, password).await?;
            let purpose = NewPurpose::PasswordLink(user, &password);
            start.leave(FreshLogin(FRESH), purpose).await
        }
        StartSso::Invite { token } => {
            let token = SecretHash::of(&token);
            // So that nobody goes to the provider with a link that does not work.
            state.db().preview_invite(&token, None).await?;
            start.leave(AnyLogin, NewPurpose::Invite(&token)).await
        }
        StartSso::App { app } => {
            let purpose = NewPurpose::App(&app);
            match app.purpose {
                AppSignInPurpose::SignIn => start.leave(AnyLogin, purpose).await,
                AppSignInPurpose::Again | AppSignInPurpose::Link => {
                    start.leave(FreshLogin(FRESH), purpose).await
                }
            }
        }
    }
}

/// Somebody who opened the server under another name would come back without their cookie, and see a
/// failure that explains nothing.
fn require_own_address(state: &AppState, headers: &HeaderMap) -> Result<(), AppError> {
    let own = state.config().public_url.origin();
    if headers.get_all(header::ORIGIN).iter().all(|it| it == own) {
        return Ok(());
    }
    let message = format!("signing in through the provider works only at {own}");
    Err(AppError::bad_request(header::ORIGIN.as_str(), message))
}

/// Where a password signs somebody in, connecting is for the account's own page.
fn require_password_is_off(state: &AppState) -> Result<(), AppError> {
    match state.config().password_sign_in {
        PasswordSignIn::Admins => Ok(()),
        PasswordSignIn::Everyone => Err(AppError::refused(
            ApiErrorCode::Conflict,
            "sign in with the password, then connect the account",
        )),
    }
}

struct Start<'a> {
    state: &'a AppState,
    provider: &'a SsoProviderState,
}

impl Start<'_> {
    /// The provider comes first, because it may not answer, and no connection to the database should
    /// wait for it. What the purpose rests on is checked when the attempt is stored.
    async fn leave<L: Login>(
        &self,
        login: L,
        purpose: NewPurpose<'_>,
    ) -> Result<(SetCookie, Json<SsoRedirect>), AppError> {
        let secret = AttemptSecret::random()
            .ok_or_else(|| AppError::Internal(anyhow::anyhow!("no randomness")))?;
        let answer = self.provider.client().authorization(&secret, login).await;
        let Authorization { url, state, .. } = answer.map_err(|error| {
            tracing::warn!(%error, "nobody can sign in through the provider");
            AppError::refused(
                ApiErrorCode::Unavailable,
                "the sign-in provider does not answer, try again later",
            )
        })?;
        let cookie = cookie::of_attempt(self.state, &state)
            .ok_or_else(|| AppError::Internal(anyhow::anyhow!("a state is no cookie name")))?;
        let hash = SecretHash::of(&AttemptState::new(&state));
        let issuer = &self.provider.config().issuer;
        self.state.db().begin_sso(&hash, issuer, purpose).await?;
        let url = url.into();
        Ok((cookie.set(&secret.to_cookie()), Json(SsoRedirect { url })))
    }
}
