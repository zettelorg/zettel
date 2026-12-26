//! Sessions that the server opens although nobody asked for one. They come in a cookie, as for a browser.

use reqwest::header::HeaderMap;

use crate::client::{Client, END_SESSION};
use crate::credentials::{Credential, SessionSecret, Wanted, keep_session, lock_for_session};
use crate::output::note;
use crate::problem::Problem;
use crate::profile::{Chosen, Target};

/// Looks after a session that came with an answer. A route that needs a session gives it a new secret: the
/// profile keeps that instead of the old one, which is worth nothing now. Any other route made a session for
/// an account that is new, and nobody could use it from here.
///
/// If this fails, the answer is still to be shown: what was asked for is done.
pub(crate) async fn settle(
    client: &Client<'_>,
    target: &Target,
    wanted: Wanted,
    headers: &HeaderMap,
) -> Result<(), Problem> {
    let Some(session) = SessionSecret::set_by(headers, client.server()) else {
        return Ok(());
    };
    match (wanted, &target.chosen) {
        (Wanted::Session, Chosen::Ours(profile)) => {
            let kept =
                lock_for_session(profile).and_then(|lock| keep_session(&lock, profile, &session));
            if kept.is_err() {
                note(
                    "It was done, and the session goes on under a new secret that could not be kept. Sign in again with `ztl login --password`.",
                );
                end(client, session).await;
            }
            kept
        }
        (
            Wanted::Session | Wanted::SessionIfAny | Wanted::Token | Wanted::TokenOrSession,
            Chosen::Nothing | Chosen::Ours(_) | Chosen::Elsewhere(_),
        ) => {
            note(
                "The account exists. Sign in with `ztl login --password`, or with an API token and `ztl login`.",
            );
            end(client, session).await;
            Ok(())
        }
    }
}

/// Whatever becomes of this, what was asked for is done.
async fn end(client: &Client<'_>, session: SessionSecret) {
    let client = client.with(Credential::Session(session));
    if client.send(&END_SESSION, &[], &()).await.is_err() {
        note(
            "A browser session of this account could not be ended. It stays open until it ends by itself, \
             or is ended in the browser, under Devices.",
        );
    }
}
