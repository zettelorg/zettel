//! Where a browser goes after the provider.

use axum::response::{IntoResponse as _, Redirect, Response};
use zettel_api::SsoFailure;

use crate::AppState;
use crate::auth::{HostCookie, SetCookie};

/// A page of the app, and what the browser gets on the way there.
pub(super) struct Landing {
    path: String,
    cookie: Option<SetCookie>,
}

impl Landing {
    /// Signed in. `path` is one of this app.
    pub(super) fn at(path: impl Into<String>, session: SetCookie) -> Self {
        Self {
            path: path.into(),
            cookie: Some(session),
        }
    }

    /// With a question that the page shows.
    pub(super) fn at_question(question: SetCookie) -> Self {
        Self {
            path: "/connect".to_owned(),
            cookie: Some(question),
        }
    }

    pub(super) fn failed_at_login(why: SsoFailure) -> Self {
        Self::failed("/login", why)
    }

    /// For somebody who is signed in and was connecting their account.
    pub(super) fn failed_at_security(why: SsoFailure) -> Self {
        Self::failed("/account/security", why)
    }

    /// Only our own word is in the address, never a text of the provider.
    fn failed(page: &str, why: SsoFailure) -> Self {
        Self {
            path: format!("{page}?sso={}", why.as_str()),
            cookie: None,
        }
    }

    /// The redirect. The address of this server comes from its settings, not from the request, and
    /// the cookie of the attempt that has ended is taken back.
    pub(super) fn into_response(self, state: &AppState, attempt: Option<&HostCookie>) -> Response {
        let address = state.config().public_url.link(&self.path);
        let ended = attempt.map(HostCookie::clear);
        (ended, self.cookie, Redirect::to(&address)).into_response()
    }
}
