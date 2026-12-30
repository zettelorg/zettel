//! Where a browser goes after the provider.

use axum::response::{IntoResponse as _, Redirect, Response};
use zettel_api::SsoFailure;

use super::app::AppAddress;
use crate::AppState;
use crate::auth::{HostCookie, SetCookie};

/// A page of ours, and what the browser gets on the way there.
pub(super) struct Landing {
    place: Place,
    cookie: Option<SetCookie>,
}

enum Place {
    /// A path of this server.
    Here(String),
    /// The desktop app on the computer of the browser.
    App(AppAddress, SsoFailure),
}

impl Landing {
    /// Signed in. `path` is one of this app.
    pub(super) fn at(path: impl Into<String>, session: SetCookie) -> Self {
        Self {
            place: Place::Here(path.into()),
            cookie: Some(session),
        }
    }

    /// With a question that the page shows.
    pub(super) fn at_question(question: SetCookie) -> Self {
        Self {
            place: Place::Here("/connect".to_owned()),
            cookie: Some(question),
        }
    }

    /// The same, about the desktop app.
    pub(super) fn at_app_question(question: SetCookie) -> Self {
        Self {
            place: Place::Here("/app-sign-in/question".to_owned()),
            cookie: Some(question),
        }
    }

    /// The desktop app waits, and says why nothing comes. Nobody is asked first: it gets no more than the word.
    pub(super) fn failed_at_app(app: AppAddress, why: SsoFailure) -> Self {
        Self {
            place: Place::App(app, why),
            cookie: None,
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
            place: Place::Here(format!("{page}?sso={}", why.as_str())),
            cookie: None,
        }
    }

    /// The redirect. The address of this server comes from its settings, not from the request, and
    /// the cookie of the attempt that has ended is taken back.
    pub(super) fn into_response(self, state: &AppState, attempt: Option<&HostCookie>) -> Response {
        let address = match self.place {
            Place::Here(path) => state.config().public_url.link(&path),
            Place::App(app, why) => app.failed(why),
        };
        let ended = attempt.map(HostCookie::clear);
        (ended, self.cookie, Redirect::to(&address)).into_response()
    }
}
