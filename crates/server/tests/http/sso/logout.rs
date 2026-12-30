//! The provider's server says that somebody signed out there.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, Result};
use axum::http::{Method, StatusCode, header};
use serde_json::json;
use tokio::task::JoinSet;
use zettel_api::ApiErrorCode;
use zettel_oidc_mock::{Ended, Endpoint, Misbehaviour, Persona, Trouble};
use zettel_test_support::fixtures::Actor;

use super::rig::{Browser, Rig, again, landed, link, sign_in};
use crate::support::{Answer, App};

const LOGOUT: &str = "/api/auth/sso/oidc/logout";

/// As the provider's server sends it: a form, and nothing about where it comes from.
pub(super) async fn send(app: &App, body: String, actor: Option<&Actor>) -> Result<Answer> {
    let mut call = app.call_from_anywhere(Method::POST, LOGOUT);
    if let Some(actor) = actor {
        call = call.cookie(actor);
    }
    call.form(body).send().await
}

/// The provider keeps its answer to the next request for a token until the test lets it go. So a sign-in stays in its
/// middle for as long as a test needs it there.
struct HeldToken<'a> {
    rig: &'a Rig,
    /// How many requests for a token had come before.
    before: u32,
}

impl<'a> HeldToken<'a> {
    fn of(rig: &'a Rig) -> Self {
        let before = rig.provider.requests().token;
        let held = Misbehaviour::At(Endpoint::Token, Trouble::Held);
        rig.provider.misbehave(held);
        Self { rig, before }
    }

    /// Waits until the server has asked for the token, and waits for it.
    async fn is_asked_for(&self) -> Result<()> {
        zettel_test_support::until("the server asks the provider for the token", async || {
            Ok(self.rig.provider.requests().token > self.before)
        })
        .await
    }

    /// Does this while the server waits for the token, and lets the answer go after it.
    async fn during<T>(self, what: impl Future<Output = Result<T>>) -> Result<T> {
        let done = match self.is_asked_for().await {
            Ok(()) => what.await,
            Err(never_asked) => Err(never_asked),
        };
        // Also when it never asked: whoever asks later is not kept until the server gives up.
        self.rig.provider.let_go();
        done
    }
}

async fn logout(rig: &Rig, ended: Ended<'_>) -> Result<Answer> {
    let token = rig.provider.logout_token(ended)?;
    send(&rig.app, format!("logout_token={token}"), None).await
}

#[tokio::test]
async fn it_ends_the_sessions_of_that_person_and_no_other() -> Result<()> {
    let rig = Rig::new().await?;
    let ben = Persona::new("ben");
    rig.connect(&rig.ana, &rig.who).await?;
    rig.connect(&rig.root, &ben).await?;
    let mut elsewhere = rig.who.clone();
    elsewhere.session = "another session".to_owned().replace(' ', "-");
    let (mut one, mut two, mut other) = Default::default();
    rig.go(&mut one, sign_in("/"), &rig.who).await?;
    rig.go(&mut two, sign_in("/"), &elsewhere).await?;
    rig.go(&mut other, sign_in("/"), &ben).await?;

    let answer = logout(&rig, Ended::SessionOf(&rig.who)).await?;
    assert_eq!(answer.status, StatusCode::NO_CONTENT);
    assert!(rig.me(&mut one).await?.is_none());
    assert!(rig.me(&mut two).await?.is_some());
    let answer = logout(&rig, Ended::AllOf(&rig.who)).await?;
    assert_eq!(answer.status, StatusCode::NO_CONTENT);
    assert!(rig.me(&mut two).await?.is_none());
    assert!(rig.me(&mut other).await?.is_some());
    // Sessions that began with a password go on, as the settings page says.
    assert!(rig.me(&mut Browser::of(&rig.ana)).await?.is_some());
    rig.db.close().await
}

#[tokio::test]
async fn only_a_token_that_holds_ends_anything() -> Result<()> {
    let rig = Rig::new().await?;
    rig.connect(&rig.ana, &rig.who).await?;
    let mut browser = Browser::default();
    rig.go(&mut browser, sign_in("/"), &rig.who).await?;
    let good = rig.provider.logout_token(Ended::SessionOf(&rig.who))?;
    rig.provider.misbehave(Misbehaviour::ForeignKey);
    let forged = rig.provider.logout_token(Ended::SessionOf(&rig.who))?;
    rig.provider.behave();
    for body in [
        String::new(),
        "logout_token=".to_owned(),
        "logout_token=x.y.z".to_owned(),
        format!("token={good}"),
        format!("logout_token={forged}"),
    ] {
        // A cookie changes nothing, not even that of an admin.
        for actor in [None, Some(&rig.root)] {
            let answer = send(&rig.app, body.clone(), actor).await?;
            let expected = (400, ApiErrorCode::BadRequest);
            assert_eq!(answer.refused_as()?, expected, "{body:.30}");
            let shown = String::from_utf8_lossy(&answer.body);
            assert!(!shown.contains(&forged[..20]), "{shown}");
        }
    }
    let json = rig.app.call_from_anywhere(Method::POST, LOGOUT);
    let json = json.json(format!(r#"{{"logout_token":"{good}"}}"#));
    assert_eq!(json.send().await?.status, StatusCode::BAD_REQUEST);
    assert!(rig.me(&mut browser).await?.is_some());

    let without = App::new(&rig.db);
    let answer = send(&without, format!("logout_token={good}"), None).await?;
    assert_eq!(answer.refused_as()?, (404, ApiErrorCode::NotFound));
    let answer = send(&rig.app, format!("logout_token={good}"), Some(&rig.root)).await?;
    assert_eq!(answer.status, StatusCode::NO_CONTENT);
    assert!(!answer.headers.contains_key(header::SET_COOKIE));
    assert!(rig.me(&mut browser).await?.is_none());
    rig.db.close().await
}

/// Whoever proves again who they are gets a new session at authentik, which then says that the old one is
/// over. That arrives during the sign-in and is about the same person, but not about this session.
#[tokio::test]
async fn the_end_of_the_session_before_does_not_disturb_a_sign_in() -> Result<()> {
    let rig = Rig::new().await?;
    rig.connect(&rig.ana, &rig.who).await?;
    for (purpose, page, who) in [
        (link(), "/connect", Persona::new("root")),
        (again(), "/account/security", rig.who.clone()),
    ] {
        let mut before = who.clone();
        before.session = "the-one-before".to_owned();
        let mut browser = Browser::of(&rig.root);
        let back = rig.at_provider(&mut browser, purpose, &who).await?;
        let token = HeldToken::of(&rig);
        let follow = browser.follow(&rig.app, &back);
        let over = token.during(logout(&rig, Ended::SessionOf(&before)));
        let (answer, over) = tokio::join!(follow, over);
        assert_eq!(over?.status, StatusCode::NO_CONTENT);
        assert_eq!(landed(&answer?)?, page);
        assert!(rig.me(&mut browser).await?.is_some());
        rig.provider.behave();
    }
    rig.db.close().await
}

/// authentik keeps the name of a session after its end. So a message from before this login can be about
/// a session of the same name, and arrive late, during the sign-in.
#[tokio::test]
async fn a_late_logout_does_not_disturb_a_sign_in() -> Result<()> {
    let rig = Rig::new().await?;
    rig.connect(&rig.ana, &rig.who).await?;
    let written = SystemTime::now() - Duration::from_secs(100);
    let written = written.duration_since(UNIX_EPOCH)?.as_secs();
    rig.provider
        .misbehave(Misbehaviour::Claim("iat", json!(written)));
    let late = rig.provider.logout_token(Ended::SessionOf(&rig.who))?;
    rig.provider.behave();

    let mut browser = Browser::default();
    let back = rig
        .at_provider(&mut browser, sign_in("/"), &rig.who)
        .await?;
    let token = HeldToken::of(&rig);
    let follow = browser.follow(&rig.app, &back);
    let arrives = token.during(send(&rig.app, format!("logout_token={late}"), None));
    let (answer, arrived) = tokio::join!(follow, arrives);
    assert_eq!(arrived?.status, StatusCode::NO_CONTENT);
    assert_eq!(landed(&answer?)?, "/");
    assert!(rig.me(&mut browser).await?.is_some());
    // Nor after it.
    let again = send(&rig.app, format!("logout_token={late}"), None).await?;
    assert_eq!(again.status, StatusCode::NO_CONTENT);
    assert!(rig.me(&mut browser).await?.is_some());
    rig.db.close().await
}

/// A question is ended as well: its login is over.
#[tokio::test]
async fn a_logout_before_the_question_ends_it() -> Result<()> {
    let rig = Rig::new().await?;
    let mut browser = Browser::of(&rig.ana);
    let back = rig.at_provider(&mut browser, link(), &rig.who).await?;
    let token = HeldToken::of(&rig);
    let follow = browser.follow(&rig.app, &back);
    let over = token.during(logout(&rig, Ended::SessionOf(&rig.who)));
    let (answer, over) = tokio::join!(follow, over);
    assert_eq!(over?.status, StatusCode::NO_CONTENT);
    assert_eq!(landed(&answer?)?, "/account/security?sso=expired");
    assert_eq!(rig.count("SELECT 1::text FROM sso_pending_links").await?, 0);
    rig.db.close().await
}

/// The provider sends it again after this, and not after a 400.
#[tokio::test]
async fn without_the_keys_the_provider_is_asked_to_try_again() -> Result<()> {
    let rig = Rig::new().await?;
    let token = rig.provider.logout_token(Ended::SessionOf(&rig.who))?;
    rig.provider.misbehave(Misbehaviour::Down);
    let answer = send(&rig.app, format!("logout_token={token}"), None).await?;
    assert_eq!(answer.refused_as()?, (503, ApiErrorCode::Unavailable));
    rig.db.close().await
}

/// The person signs out at the provider while the server still waits for the token. The logout finds no
/// session yet, and the session that follows must not outlive the one at the provider.
#[tokio::test]
async fn a_logout_during_a_sign_in_is_not_missed() -> Result<()> {
    let rig = Rig::new().await?;
    rig.connect(&rig.ana, &rig.who).await?;
    let mut browser = Browser::default();
    let back = rig
        .at_provider(&mut browser, sign_in("/"), &rig.who)
        .await?;
    let token = HeldToken::of(&rig);
    let mut tasks = JoinSet::new();
    tasks.spawn({
        let app = rig.app.clone();
        async move {
            let answer = browser.follow(&app, &back).await;
            (browser, answer)
        }
    });
    token.is_asked_for().await?;
    let answer = logout(&rig, Ended::SessionOf(&rig.who)).await?;
    assert_eq!(answer.status, StatusCode::NO_CONTENT);
    assert!(
        tasks.try_join_next().is_none(),
        "the sign-in was over already"
    );
    rig.provider.let_go();
    let (mut browser, answer) = tasks.join_next().await.context("no task")??;
    assert_eq!(landed(&answer?)?, "/login?sso=expired");
    assert!(rig.me(&mut browser).await?.is_none());
    assert_eq!(rig.count("SELECT 1::text FROM sso_sessions").await?, 0);

    // The next one is not disturbed by it.
    rig.provider.behave();
    let answer = rig.go(&mut browser, sign_in("/"), &rig.who).await?;
    assert_eq!(landed(&answer)?, "/");
    assert!(rig.me(&mut browser).await?.is_some());
    rig.db.close().await
}
