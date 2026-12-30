//! `/api/auth/app`: signing in to the desktop app through the browser of the system.
//!
//! The browser makes the attempt, as for a sign-in of its own, and comes back to the same address. But it is
//! signed in to nothing then. It is asked whether to let the app in, and a yes gives it a code to take to the app,
//! at an address of the computer itself. The app exchanges the code for its session.
//!
//! Nobody can ask how an attempt stands, or for its code once more. Whoever could, would send the address of an
//! attempt of their own to somebody else and collect that person's session.

use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use zettel_api::{
    AnswerAppSignIn, AppSignIn, AppSignInAddress, AppSignInAnswer, AppSignInCode, AppSignInEnd,
    AppSignInPurpose, AppSignInQuestion, AppSignInState, ClaimAppSession, SsoFailure,
};
use zettel_db::sso::{
    AppAttempt, AppClaim, AppClaimed, AppGets, AppWaits, HeldAppSignIn, PendingSecret, SsoOutcome,
};
use zettel_db::{Refusal, SecretHash, SessionPrincipal, SessionSecret};
use zettel_oidc::Answer;

use super::cookie;
use super::finish::{Attempt, Finish, require_fresh, server_trouble};
use super::landing::Landing;
use super::person::Newcomer;
use super::provider::SsoProviderState;
use crate::app_error::AppError;
use crate::auth::{HostCookie, MaybeSession, PresentedSession, SetCookie, random_bytes};
use crate::error::PublicRefusals;
use crate::http::{Body, Client};
use crate::{ApiError, AppState};

/// Where the app waits on the computer of the person. It is written here, from a number and from 32 bytes, so
/// that nobody can have a code sent to another place.
#[derive(Debug, Clone, Copy)]
pub(super) struct AppAddress(AppWaits);

impl AppAddress {
    pub(super) fn of(app: &AppSignIn) -> Self {
        Self(AppWaits {
            port: app.port,
            state: app.state,
        })
    }

    fn with(self, name: &str, value: &str) -> String {
        let AppWaits { port, state } = self.0;
        let state: String = AppSignInState::into(state);
        format!(
            "http://127.0.0.1:{}/?state={state}&{name}={value}",
            port.get()
        )
    }

    fn code(self, code: &AppSignInCode) -> String {
        self.with("code", code.expose())
    }

    pub(super) fn failed(self, why: SsoFailure) -> String {
        self.with("error", why.as_str())
    }
}

/// What this browser is asked: whether to let the desktop app on its computer in, and as whom.
///
/// `not_found`: nothing, it was answered, or it took too long.
#[utoipa::path(
    get,
    path = "/api/auth/app",
    tag = "session",
    extensions(("x-audience" = json!("public"))),
    responses(
        (status = 200, description = "The question", body = AppSignInQuestion),
        PublicRefusals,
        (status = 404, response = ApiError),
    )
)]
pub(crate) async fn get_app_sign_in(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<AppSignInQuestion>, AppError> {
    let question = Question::find(&state, &headers)?;
    let config = question.provider.config();
    let held = state.db().app_question(&question.secret, &config.issuer);
    let HeldAppSignIn { id, purpose, who } = held.await?.ok_or(Refusal::NOTHING_TO_CONFIRM)?;
    Ok(Json(AppSignInQuestion {
        id,
        purpose,
        provider: config.name.clone(),
        who,
    }))
}

/// Answers whether to let the desktop app in, and says where the browser tells it.
///
/// After a yes that address has a code, which is worth one try for a minute, and only to the app that began this.
/// The browser itself is signed in to nothing, and its own session stays as it is.
///
/// `not_found`: there is nothing to answer, it took too long, or another tab has been asked something else since.
#[utoipa::path(
    post,
    path = "/api/auth/app",
    tag = "session",
    extensions(("x-audience" = json!("public")), ("x-effect" = json!("change"))),
    request_body = AnswerAppSignIn,
    responses(
        (status = 200, description = "Where to go", body = AppSignInAddress),
        PublicRefusals,
        (status = 404, response = ApiError),
    )
)]
pub(crate) async fn answer_app_sign_in(
    State(state): State<AppState>,
    headers: HeaderMap,
    Body(AnswerAppSignIn { id, answer }): Body<AnswerAppSignIn>,
) -> Result<(SetCookie, Json<AppSignInAddress>), AppError> {
    let Question {
        provider,
        cookie,
        secret,
    } = Question::find(&state, &headers)?;
    let (db, issuer) = (state.db(), &provider.config().issuer);
    let url = match answer {
        AppSignInAnswer::Yes => {
            let code = AppSignInCode::from_bytes(&random_bytes()?);
            let hash = SecretHash::of(&code);
            let app = db.answer_app_sign_in(&secret, issuer, id, Some(&hash));
            AppAddress(app.await?).code(&code)
        }
        AppSignInAnswer::No => {
            let app = db.answer_app_sign_in(&secret, issuer, id, None);
            AppAddress(app.await?).failed(SsoFailure::Cancelled)
        }
    };
    Ok((cookie.clear(), Json(AppSignInAddress { url })))
}

/// Exchanges the code that a browser brought to the desktop app for a session of the app.
///
/// The app sends it with the cookies that it has for this server. The session it had is replaced, and the
/// cookie of the new one comes with the answer. For `link` there is no new session: the account of the one that
/// it has is what the question at `/connect` is about.
///
/// A code is worth one try. `refused` says `expired` for one that is unknown, used or older than a minute, and for
/// the wrong verifier or another purpose: whoever tries learns nothing about which it was.
#[utoipa::path(
    post,
    path = "/api/auth/app/session",
    tag = "session",
    extensions(("x-audience" = json!("public")), ("x-effect" = json!("change"))),
    request_body = ClaimAppSession,
    responses(
        (status = 200, description = "How the sign-in ended", body = AppSignInEnd),
        PublicRefusals,
    )
)]
pub(crate) async fn claim_app_session(
    State(state): State<AppState>,
    MaybeSession(principal): MaybeSession,
    PresentedSession(replaced): PresentedSession,
    client: Client,
    Body(claim): Body<ClaimAppSession>,
) -> (Option<SetCookie>, Json<AppSignInEnd>) {
    let Some(provider) = state.sso() else {
        // The server was started without one while the code was on its way.
        return (
            None,
            refused(nothing_for(&state, &SecretHash::of(&claim.code)).await),
        );
    };
    let finish = Finish::new(&state, provider, replaced.as_ref(), &client);
    match finish.let_in(&claim, principal.as_ref()).await {
        Ok((cookie, end)) => (Some(cookie), Json(end)),
        Err(why) => (None, refused(why)),
    }
}

/// Why whoever brings this code gets nothing for it, before anybody asks what it was for. It is used up by that.
async fn nothing_for(state: &AppState, code: &SecretHash<AppSignInCode>) -> SsoFailure {
    match state.db().forget_code(code).await {
        Ok(()) => SsoFailure::Expired,
        Err(error) => server_trouble(error),
    }
}

fn refused(why: SsoFailure) -> Json<AppSignInEnd> {
    Json(AppSignInEnd::Refused { why })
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
            let cookie = cookie::of_app(state)?;
            Some(Self {
                provider: state.sso()?,
                secret: cookie::question(&cookie, headers)?,
                cookie,
            })
        };
        find().ok_or_else(|| Refusal::NOTHING_TO_CONFIRM.into())
    }
}

impl Finish<'_> {
    /// The browser has come back for the app. It gets the question and no session, and the one that it has is not
    /// even looked at.
    pub(super) async fn ask_for_app(
        &self,
        app: AppSignIn,
        attempt: Attempt<'_>,
    ) -> Result<Landing, SsoFailure> {
        let Attempt {
            began,
            answer,
            code,
            issuer,
        } = attempt;
        let (newcomer, logged_in_at) = match (app.purpose, answer) {
            (AppSignInPurpose::SignIn, Some(Answer::AnyLogin(returned))) => {
                let it = self.redeem(returned, code, issuer).await?;
                (self.newcomer(it.person, it.refresh), None)
            }
            (
                AppSignInPurpose::Again | AppSignInPurpose::Link,
                Some(Answer::FreshLogin(returned)),
            ) => {
                let it = self.redeem(returned, code, issuer).await?;
                let at = require_fresh(&it, began)?;
                (self.newcomer(it.person, it.refresh), Some(at))
            }
            (AppSignInPurpose::SignIn, Some(Answer::FreshLogin(_)) | None)
            | (
                AppSignInPurpose::Again | AppSignInPurpose::Link,
                Some(Answer::AnyLogin(_)) | None,
            ) => return Err(SsoFailure::Expired),
        };
        let attempt = AppAttempt {
            app,
            began,
            logged_in_at,
        };
        let cookie = cookie::of_app(self.state).ok_or(SsoFailure::ServerTrouble)?;
        let secret = PendingSecret::from_bytes(&random_bytes().map_err(server_trouble)?);
        let hash = SecretHash::of(&secret);
        let who = newcomer.at(&self.provider.config().issuer);
        let held = (self.state.db()).hold_app_sign_in(&hash, &attempt, &who, self.admit());
        held.await.map_err(server_trouble)?.inspect_err(|why| {
            tracing::info!(why = why.as_str(), "the app cannot be let in");
        })?;
        if self.has_ended_meanwhile(&newcomer).await? {
            return Err(SsoFailure::Expired);
        }
        Ok(Landing::at_app_question(cookie.set(secret.expose())))
    }

    /// What a code is worth to the app that brings it, and the cookie that goes with it.
    async fn let_in(
        &self,
        ClaimAppSession {
            purpose,
            code,
            verifier,
        }: &ClaimAppSession,
        principal: Option<&SessionPrincipal>,
    ) -> Result<(SetCookie, AppSignInEnd), SsoFailure> {
        let random = random_bytes().map_err(server_trouble)?;
        let (code, verifier) = (SecretHash::of(code), SecretHash::of(verifier));
        let claim = AppClaim {
            issuer: &self.provider.config().issuer,
            purpose: *purpose,
            code: &code,
            verifier: &verifier,
        };
        match purpose {
            AppSignInPurpose::SignIn | AppSignInPurpose::Again => {
                let secret = SessionSecret::from_bytes(&random);
                let token = SecretHash::of(&secret);
                let (rules, admit) = (self.provider.rules(), self.admit());
                let gets = AppGets::Session {
                    rules: &rules,
                    admit,
                    // The database knows when they logged in.
                    session: self.session(&token, None),
                };
                let (newcomer, outcome) = self.claim(&claim, gets).await?;
                let (user, _) = self.settled(Ok(outcome), &newcomer).await?;
                self.follow_groups(user, &newcomer, &token).await?;
                let cookie = self.state.session_cookie().set(&secret);
                Ok((cookie, AppSignInEnd::SignedIn))
            }
            AppSignInPurpose::Link => {
                let Some(principal) = principal else {
                    return Err(nothing_for(self.state, &code).await);
                };
                let cookie = cookie::of_question(self.state).ok_or(SsoFailure::ServerTrouble)?;
                let secret = PendingSecret::from_bytes(&random);
                let gets = AppGets::Question {
                    principal,
                    secret: &SecretHash::of(&secret),
                };
                let (newcomer, outcome) = self.claim(&claim, gets).await?;
                self.settled(Ok(outcome), &newcomer).await?;
                Ok((cookie.set(secret.expose()), AppSignInEnd::Asked))
            }
        }
    }

    async fn claim(
        &self,
        claim: &AppClaim<'_>,
        gets: AppGets<'_>,
    ) -> Result<(Newcomer, SsoOutcome), SsoFailure> {
        let claimed = self.state.db().claim_app_session(claim, gets).await;
        match claimed.map_err(server_trouble)? {
            AppClaimed::By(person, outcome) => Ok((Newcomer::known(*person), outcome)),
            AppClaimed::Nothing => {
                tracing::info!("somebody brought a code of the desktop app that is worth nothing");
                Err(SsoFailure::Expired)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use zettel_api::AppPort;

    use super::*;

    #[test]
    fn the_address_of_the_app_is_on_this_computer_and_nothing_else_is_in_it() {
        let state = AppSignInState::from([0xab; 32]);
        let app = AppAddress(AppWaits {
            port: AppPort::MAX,
            state,
        });
        let known = format!("http://127.0.0.1:65535/?state={}", "ab".repeat(32));
        let code = AppSignInCode::from_bytes(&[0xcd; 32]);
        assert_eq!(app.code(&code), format!("{known}&code={}", "cd".repeat(32)));
        let failed = app.failed(SsoFailure::NoAccount);
        assert_eq!(failed, format!("{known}&error=no_account"));
    }
}
