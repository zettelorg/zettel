//! Coming back from the provider.

use std::time::{Duration, Instant};

use axum::extract::{RawQuery, State};
use axum::http::HeaderMap;
use axum::response::Response;
use url::form_urlencoded;
use zettel_api::{ProviderKey, SsoFailure};
use zettel_db::SecretHash;
use zettel_db::sso::{AttemptState, SsoAttempt, SsoPurpose};

use super::app::AppAddress;
use super::finish::{Finish, server_trouble};
use super::landing::Landing;
use super::provider::{SsoProviderState, provider};
use super::{ProviderPath, cookie};
use crate::AppState;
use crate::app_error::AppError;
use crate::auth::{HostCookie, PresentedSession};
use crate::http::{Client, PathParams};

/// Shorter than the limit for every request, whose answer would be JSON. The client of the provider
/// gives up after 20 seconds, so this is for the database.
const TIME_LIMIT: Duration = Duration::from_secs(27);

/// Where the provider sends the browser back to.
///
/// Always answers with a redirect, whatever is wrong with the request, the provider or this server:
/// a person must not end on a page of JSON. It leads to where the attempt was meant to go, to
/// `/connect` with a question before an account is connected, or to `/login?sso=…` or
/// `/account/security?sso=…` with an `SsoFailure`. A browser that does this for the desktop app gets a question at
/// `/app-sign-in/question`, and goes to the app on its own computer with an `SsoFailure`.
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
pub(crate) async fn finish_sso_sign_in(
    State(state): State<AppState>,
    path: Result<PathParams<ProviderPath>, AppError>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
    PresentedSession(replaced): PresentedSession,
    client: Client,
) -> Response {
    let began = Instant::now();
    let query = Query::read(query.as_deref().unwrap_or_default());
    let known = path.and_then(|PathParams(path)| provider(&state, &path.provider));
    let attempt = known
        .ok()
        .zip(query.state.as_deref())
        .and_then(|(provider, attempt)| Begun::find(&state, provider, &headers, attempt));
    let Some(begun) = attempt else {
        return Landing::failed_at_login(SsoFailure::Expired).into_response(&state, None);
    };
    let finish = Finish {
        began,
        ..Finish::new(&state, begun.provider, replaced.as_ref(), &client)
    };
    let landing = tokio::time::timeout(TIME_LIMIT, begun.finish(&finish, &query)).await;
    // Whom the attempt was for is not known, or it would have ended a moment before (`in_time`).
    let landing = landing.unwrap_or_else(|_elapsed| Landing::failed_at_login(gave_up()));
    landing.into_response(&state, Some(&begun.cookie))
}

fn gave_up() -> SsoFailure {
    tracing::error!("a sign-in through the provider took too long and was given up");
    SsoFailure::ServerTrouble
}

/// What comes of an attempt that was taken, or that it took too long: whoever waits for it hears that too.
async fn in_time(
    began: Instant,
    finishing: impl Future<Output = Result<Landing, SsoFailure>>,
) -> Result<Landing, SsoFailure> {
    let landing = tokio::time::timeout_at((began + TIME_LIMIT).into(), finishing).await;
    landing.unwrap_or_else(|_elapsed| Err(gave_up()))
}

/// The parameters, each only if it is there once. A second one could have been added by somebody who
/// hopes that it is read differently elsewhere.
#[derive(Default)]
struct Query {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
    issuer: Option<String>,
}

impl Query {
    /// Whatever is not UTF-8 is replaced, and then fits nothing.
    fn read(query: &str) -> Self {
        let one = |name: &str| {
            let pairs = form_urlencoded::parse(query.as_bytes());
            let mut values = pairs.filter(|(key, _)| key == name).map(|(_, value)| value);
            match (values.next(), values.next()) {
                (Some(value), None) => Some(value.into_owned()),
                (None | Some(_), _) => None,
            }
        };
        Self {
            code: one("code"),
            state: one("state"),
            error: one("error"),
            issuer: one("iss"),
        }
    }
}

/// An attempt that this very browser began.
struct Begun<'a> {
    provider: &'a SsoProviderState,
    cookie: HostCookie,
    secret: zettel_oidc::AttemptSecret,
    state: &'a str,
}

impl<'a> Begun<'a> {
    /// Asks nobody, so a made-up callback costs nothing.
    fn find(
        state: &AppState,
        provider: &'a SsoProviderState,
        headers: &HeaderMap,
        attempt: &'a str,
    ) -> Option<Self> {
        let cookie = cookie::of_attempt(state, attempt)?;
        let secret = cookie::attempt_secret(&cookie, headers, attempt)?;
        Some(Self {
            provider,
            cookie,
            secret,
            state: attempt,
        })
    }

    async fn finish(&self, finish: &Finish<'_>, query: &Query) -> Landing {
        let attempt = match self.take(finish).await {
            Ok(attempt) => attempt,
            Err(why) => return Landing::failed_at_login(why),
        };
        let told = Told::of(&attempt.purpose);
        let landing = match query.outcome() {
            Ok(code) => {
                let answer = self.secret.answer(self.state);
                let issuer = query.issuer.as_deref();
                // On the heap: it is large, and two limits are around it.
                let finishing = Box::pin(finish.with(attempt, answer, code, issuer));
                in_time(finish.began, finishing).await
            }
            Err(why) => Err(why),
        };
        landing.unwrap_or_else(|why| told.failed(why))
    }

    /// Uses the attempt up before the provider is asked, so that a second callback does nothing.
    async fn take(&self, finish: &Finish<'_>) -> Result<SsoAttempt, SsoFailure> {
        let hash = SecretHash::of(&AttemptState::new(self.state));
        let issuer = &self.provider.config().issuer;
        let taken = finish.state.db().take_sso_attempt(&hash, issuer).await;
        taken.map_err(server_trouble)?.ok_or(SsoFailure::Expired)
    }
}

/// Who hears why an attempt failed.
enum Told {
    AtLogin,
    AtSecurity,
    App(AppAddress),
}

impl Told {
    fn of(purpose: &SsoPurpose) -> Self {
        match purpose {
            SsoPurpose::App(app) => Self::App(AppAddress::of(app)),
            SsoPurpose::Link(_) => Self::AtSecurity,
            SsoPurpose::SignIn(_)
            | SsoPurpose::Again(_)
            | SsoPurpose::Invite(_)
            | SsoPurpose::PasswordLink(_) => Self::AtLogin,
        }
    }

    fn failed(self, why: SsoFailure) -> Landing {
        match self {
            Self::AtLogin => Landing::failed_at_login(why),
            Self::AtSecurity => Landing::failed_at_security(why),
            Self::App(app) => Landing::failed_at_app(app, why),
        }
    }
}

/// What a provider may say instead of a code (RFC 6749 and OpenID Connect).
const ERRORS: [(&str, SsoFailure); 12] = [
    ("access_denied", SsoFailure::Cancelled),
    ("login_required", SsoFailure::Cancelled),
    ("interaction_required", SsoFailure::Cancelled),
    ("consent_required", SsoFailure::Cancelled),
    ("account_selection_required", SsoFailure::Cancelled),
    ("temporarily_unavailable", SsoFailure::ProviderUnavailable),
    ("server_error", SsoFailure::ProviderUnavailable),
    ("invalid_request", SsoFailure::ProviderRefused),
    ("unauthorized_client", SsoFailure::ProviderRefused),
    ("unsupported_response_type", SsoFailure::ProviderRefused),
    ("invalid_scope", SsoFailure::ProviderRefused),
    ("request_not_supported", SsoFailure::ProviderRefused),
];

impl Query {
    /// The code, or why there is none. Another text than the known ones is not logged: anybody can
    /// write one into the address.
    fn outcome(&self) -> Result<&str, SsoFailure> {
        if let Some(error) = self.error.as_deref() {
            let known = ERRORS.iter().find(|(word, _)| *word == error);
            let (word, why) = known.map_or(
                ("something that is no error", SsoFailure::ProviderRefused),
                |(word, why)| (*word, *why),
            );
            tracing::warn!(error = word, "the provider sends nobody");
            return Err(why);
        }
        self.code.as_deref().ok_or_else(|| {
            tracing::warn!("the provider sends neither a code nor an error");
            SsoFailure::ProviderRefused
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The handler has the same limit around all of it, and knows nobody to tell. This one has to come first.
    #[tokio::test(start_paused = true)]
    async fn what_takes_too_long_is_an_answer_for_whoever_waits() {
        // The clock of the test, which stands still, and not the one that runs.
        let began = tokio::time::Instant::now().into_std();
        let finishing = in_time(began, std::future::pending());
        let answer = tokio::time::timeout(TIME_LIMIT, finishing).await;
        let why = answer.map(|landing| landing.err());
        assert_eq!(why, Ok(Some(SsoFailure::ServerTrouble)));
    }

    #[test]
    fn a_parameter_counts_only_once() {
        let query = Query::read("code=a&state=b%2Bc&code=d&iss=&error=%ff");
        assert_eq!(query.code, None);
        assert_eq!(query.state.as_deref(), Some("b+c"));
        assert_eq!(query.issuer.as_deref(), Some(""));
        assert_eq!(query.error.as_deref(), Some("\u{fffd}"));
        assert_eq!(query.outcome(), Err(SsoFailure::ProviderRefused));
        assert_eq!(Query::read("code=a").outcome(), Ok("a"));
        let denied = Query::read("code=a&error=access_denied");
        assert_eq!(denied.outcome(), Err(SsoFailure::Cancelled));
        assert_eq!(Query::read("").outcome(), Err(SsoFailure::ProviderRefused));
    }
}
