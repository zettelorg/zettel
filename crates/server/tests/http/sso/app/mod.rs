//! Signing in to the desktop app through the browser of the system: the app and the browser are two, with cookies
//! of their own.

mod ends;
mod followed;
mod refused;
mod way;

use anyhow::{Context as _, Result, ensure};
use axum::http::header;
use serde_json::{Value, json};
use zettel_api::{
    AppSignInAddress, AppSignInCode, AppSignInEnd, AppSignInPurpose, AppSignInQuestion,
    AppSignInVerifier, SsoFailure,
};
use zettel_db::SecretHash;
use zettel_oidc_mock::Persona;
use zettel_test_support::fixtures::Actor;

use super::rig::{Browser, Rig, landed};
use crate::support::Answer;

pub(super) const QUESTION: &str = "/api/auth/app";
pub(super) const SESSION: &str = "/api/auth/app/session";
/// Every session, and every answer that waits for the app.
pub(super) const SESSIONS: &str = "SELECT id::text FROM sessions ORDER BY id";
pub(super) const WAITING: &str = "SELECT id::text FROM sso_app_sign_ins";

/// The desktop app of somebody, on its way to a session.
pub(super) struct TheApp {
    /// Its own cookies.
    pub(super) window: Browser,
    pub(super) purpose: AppSignInPurpose,
    pub(super) verifier: AppSignInVerifier,
    /// `state` and `port`, as they are in the address that it waits at.
    pub(super) waits_at: String,
    state: String,
}

const PORT: u16 = 49_152;

impl TheApp {
    pub(super) fn new(purpose: AppSignInPurpose, n: u8) -> Self {
        let state = hex::encode([n.wrapping_add(100); 32]);
        Self {
            window: Browser::default(),
            purpose,
            verifier: AppSignInVerifier::from_bytes(&[n; 32]),
            waits_at: format!("http://127.0.0.1:{PORT}/?state={state}&"),
            state,
        }
    }

    pub(super) fn of(actor: &Actor, purpose: AppSignInPurpose, n: u8) -> Self {
        Self {
            window: Browser::of(actor),
            ..Self::new(purpose, n)
        }
    }

    /// What the browser is given.
    pub(super) fn start(&self) -> Value {
        let challenge = SecretHash::of(&self.verifier);
        json!({ "purpose": "app", "app": {
            "purpose": self.purpose, "challenge": hex::encode(challenge.as_bytes()), "state": self.state,
            "port": PORT,
        } })
    }

    pub(super) fn brings(&self, code: &AppSignInCode) -> Value {
        json!({ "purpose": self.purpose, "code": code, "verifier": self.verifier })
    }

    /// What the browser told it at the address that it waits at, if that was meant for it.
    pub(super) fn hears(&self, address: &str) -> Result<Result<AppSignInCode, String>> {
        let told = address.strip_prefix(&self.waits_at);
        let told = told.with_context(|| format!("another place: {address}"))?;
        Ok(match told.split_once('=').context("nothing")? {
            ("code", code) => Ok(AppSignInCode::try_from(code.to_owned())?),
            (_, why) => Err(why.to_owned()),
        })
    }
}

impl Rig {
    /// The browser goes to the provider for the app, and comes back to a question.
    pub(super) async fn to_question(
        &self,
        app: &TheApp,
        browser: &mut Browser,
        who: &Persona,
    ) -> Result<AppSignInQuestion> {
        let answer = self.go(browser, app.start(), who).await?;
        ensure!(landed(&answer)? == "/app-sign-in/question", "{answer:?}");
        browser.get(&self.app, QUESTION).await?.json()
    }

    pub(super) async fn answer(
        &self,
        browser: &mut Browser,
        question: &AppSignInQuestion,
        answer: &str,
    ) -> Result<String> {
        let body = json!({ "id": question.id, "answer": answer });
        let answer = browser.post(&self.app, QUESTION, body).await?;
        let AppSignInAddress { url } = answer.json()?;
        Ok(url)
    }

    /// The same, and a yes. The code is on its way to the app.
    pub(super) async fn to_code(&self, app: &TheApp, who: &Persona) -> Result<AppSignInCode> {
        let mut browser = Browser::default();
        let question = self.to_question(app, &mut browser, who).await?;
        let url = self.answer(&mut browser, &question, "yes").await?;
        app.hears(&url)?.ok().context("no code")
    }

    pub(super) async fn claims(&self, app: &mut TheApp, code: &AppSignInCode) -> Result<Answer> {
        let brought = app.brings(code);
        app.window.post(&self.app, SESSION, brought).await
    }

    /// Whoever tries this gets nothing, and learns no more than that.
    pub(super) async fn gets_nothing(&self, browser: &mut Browser, body: Value) -> Result<()> {
        let before = self.db.texts(SESSIONS, &[]).await?;
        let answer = browser.post(&self.app, SESSION, body).await?;
        let expired = AppSignInEnd::Refused {
            why: SsoFailure::Expired,
        };
        ensure!(answer.json::<AppSignInEnd>()? == expired, "{answer:?}");
        ensure!(
            !answer.headers.contains_key(header::SET_COOKIE),
            "{answer:?}"
        );
        ensure!(self.db.texts(SESSIONS, &[]).await? == before, "a session");
        Ok(())
    }
}
