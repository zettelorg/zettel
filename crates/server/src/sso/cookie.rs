//! What a browser holds on its way through the provider: the secret of each attempt, and later that of
//! the question before an account is connected, or before the desktop app is let in.

use std::time::Duration;

use axum::http::HeaderMap;
use zettel_db::SecretHash;
use zettel_db::sso::PendingSecret;
use zettel_oidc::AttemptSecret;

use crate::AppState;
use crate::auth::HostCookie;

/// As long as the rows in the database that belong to the cookies.
const LIFETIME: Duration = Duration::from_secs(10 * 60);

/// How much of `state` tells the attempts of one browser apart.
const SUFFIX: usize = 8;

fn cookie(state: &AppState) -> HostCookie {
    HostCookie::new(&state.config().public_url, "zettel_sso", LIFETIME)
}

/// The cookie of the attempt that `attempt_state` belongs to. A browser may have several under way,
/// one in each tab. `None` if this cannot be the `state` of an attempt.
pub(super) fn of_attempt(state: &AppState, attempt_state: &str) -> Option<HostCookie> {
    cookie(state).with_suffix(attempt_state.get(..SUFFIX)?)
}

/// The secret of the attempt, if this browser began it.
pub(super) fn attempt_secret(
    cookie: &HostCookie,
    headers: &HeaderMap,
    attempt_state: &str,
) -> Option<AttemptSecret> {
    cookie
        .read(headers)
        .filter_map(AttemptSecret::from_cookie)
        .find(|secret| secret.answer(attempt_state).is_some())
}

/// The cookie of the question. A new question takes the place of an older one.
pub(super) fn of_question(state: &AppState) -> Option<HostCookie> {
    // Not as long as the other suffixes, so none of them can be this one.
    cookie(state).with_suffix("connect")
}

/// The same for the question whether to let the desktop app in.
pub(super) fn of_app(state: &AppState) -> Option<HostCookie> {
    cookie(state).with_suffix("app")
}

pub(super) fn question(
    cookie: &HostCookie,
    headers: &HeaderMap,
) -> Option<SecretHash<PendingSecret>> {
    let secret = cookie.read(headers).find_map(PendingSecret::parse)?;
    Some(SecretHash::of(&secret))
}
