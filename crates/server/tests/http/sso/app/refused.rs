//! What gets the app no session.

use anyhow::{Context as _, Result};
use serde_json::json;
use zettel_api::{ApiErrorCode, AppSignInCode, AppSignInId, AppSignInPurpose, AppSignInVerifier};
use zettel_oidc_mock::Persona;

use super::super::rig::{Browser, CALLBACK, CONNECT, Rig, START};
use super::{QUESTION, SESSION, SESSIONS, TheApp, WAITING};
use crate::support::App;

#[tokio::test]
async fn a_code_works_once() -> Result<()> {
    let rig = Rig::new().await?;
    rig.connect(&rig.ana, &rig.who).await?;
    let mut app = TheApp::new(AppSignInPurpose::SignIn, 1);
    let code = rig.to_code(&app, &rig.who).await?;
    rig.claims(&mut app, &code).await?;
    rig.gets_nothing(&mut Browser::default(), app.brings(&code))
        .await?;
    // Nor does it take the session that it gave.
    let brought = app.brings(&code);
    rig.gets_nothing(&mut app.window, brought).await?;
    assert!(rig.me(&mut app.window).await?.is_some());
    rig.db.close().await
}

/// Two at the same moment, too: a program that saw the code, and the app.
#[tokio::test]
async fn a_code_works_once_at_the_same_moment() -> Result<()> {
    let rig = Rig::new().await?;
    rig.connect(&rig.ana, &rig.who).await?;
    let app = TheApp::new(AppSignInPurpose::SignIn, 1);
    let code = rig.to_code(&app, &rig.who).await?;
    let before = rig.count(SESSIONS).await?;
    let claim = async || {
        let mut browser = Browser::default();
        browser.post(&rig.app, SESSION, app.brings(&code)).await
    };
    let (one, two, three) = tokio::join!(claim(), claim(), claim());
    for answer in [one?, two?, three?] {
        assert_eq!(answer.status, 200);
    }
    assert_eq!(rig.count(SESSIONS).await?, before + 1);
    rig.db.close().await
}

#[tokio::test]
async fn a_code_is_too_old_after_a_minute() -> Result<()> {
    let rig = Rig::new().await?;
    rig.connect(&rig.ana, &rig.who).await?;
    let mut app = TheApp::new(AppSignInPurpose::SignIn, 1);
    let code = rig.to_code(&app, &rig.who).await?;
    let lasts = "SELECT (expires_at <= now() + interval '1 minute')::text FROM sso_app_sign_ins";
    let lasts = rig.db.texts(lasts, &[]).await?;
    assert_eq!(lasts, [Some("true".to_owned())]);
    let over = "UPDATE sso_app_sign_ins SET expires_at = now()";
    rig.db.run(over, &[]).await?;
    let brought = app.brings(&code);
    rig.gets_nothing(&mut app.window, brought).await?;
    assert_eq!(rig.count(WAITING).await?, 0);
    rig.db.close().await
}

/// Whoever sees the code on its way has no verifier. A wrong one uses the code up.
#[tokio::test]
async fn a_code_is_worth_nothing_to_anybody_but_the_app_that_began() -> Result<()> {
    let rig = Rig::new().await?;
    rig.connect(&rig.ana, &rig.who).await?;
    let app = TheApp::new(AppSignInPurpose::SignIn, 1);
    let mut thief = Browser::default();
    let wrong = AppSignInVerifier::from_bytes(&[9; 32]);
    // The challenge is known to whoever sees the address that the browser opened.
    let challenge = app.start()["app"]["challenge"].clone();
    for verifier in [json!(wrong), challenge] {
        let code = rig.to_code(&app, &rig.who).await?;
        let stolen = json!({ "purpose": "sign_in", "code": code, "verifier": verifier });
        rig.gets_nothing(&mut thief, stolen).await?;
        rig.gets_nothing(&mut thief, app.brings(&code)).await?;
    }
    // What somebody was asked about for one thing is worth nothing for another.
    let link = TheApp::of(&rig.root, AppSignInPurpose::Link, 2);
    for (asked, other) in [
        (&app, "again"),
        (&app, "link"),
        (&link, "sign_in"),
        (&link, "again"),
    ] {
        let code = rig.to_code(asked, &rig.who).await?;
        let mut brought = asked.brings(&code);
        brought["purpose"] = json!(other);
        rig.gets_nothing(&mut link.window.clone(), brought).await?;
    }
    let unknown = AppSignInCode::from_bytes(&[7; 32]);
    rig.gets_nothing(&mut thief, app.brings(&unknown)).await?;
    assert_eq!(rig.count(WAITING).await?, 0);
    rig.db.close().await
}

#[tokio::test]
async fn a_no_tells_the_app_and_leaves_nothing() -> Result<()> {
    let rig = Rig::new().await?;
    rig.connect(&rig.ana, &rig.who).await?;
    let app = TheApp::new(AppSignInPurpose::SignIn, 1);
    let mut browser = Browser::default();
    let question = rig.to_question(&app, &mut browser, &rig.who).await?;
    let url = rig.answer(&mut browser, &question, "no").await?;
    assert_eq!(app.hears(&url)?.err().as_deref(), Some("cancelled"));
    assert_eq!(rig.count(WAITING).await?, 0);
    let yes = json!({ "id": question.id, "answer": "yes" });
    let answer = browser.post(&rig.app, QUESTION, yes).await?;
    assert_eq!(answer.refused_as()?, (404, ApiErrorCode::NotFound));
    rig.db.close().await
}

/// One tab is asked about Ana and a later one about somebody else. A yes in the first must not let the app in as
/// the second.
#[tokio::test]
async fn an_answer_counts_for_the_question_on_the_screen_only() -> Result<()> {
    let rig = Rig::new().await?;
    let ben = Persona::new("ben");
    rig.connect(&rig.ana, &rig.who).await?;
    rig.connect(&rig.root, &ben).await?;
    let (one, two) = (
        TheApp::new(AppSignInPurpose::SignIn, 1),
        TheApp::new(AppSignInPurpose::SignIn, 2),
    );
    let mut browser = Browser::default();
    let first = rig.to_question(&one, &mut browser, &rig.who).await?;
    rig.to_question(&two, &mut browser, &ben).await?;
    for id in [first.id, AppSignInId::generate()] {
        let yes = json!({ "id": id, "answer": "yes" });
        let answer = browser.post(&rig.app, QUESTION, yes).await?;
        assert_eq!(answer.refused_as()?, (404, ApiErrorCode::NotFound));
    }
    rig.db
        .run("UPDATE sso_app_sign_ins SET expires_at = now()", &[])
        .await?;
    let answer = browser.get(&rig.app, QUESTION).await?;
    assert_eq!(answer.refused_as()?, (404, ApiErrorCode::NotFound));
    rig.db.close().await
}

/// The app waits, so it hears why nobody comes. The browser keeps nothing of it.
#[tokio::test]
async fn the_app_hears_why_nobody_is_let_in() -> Result<()> {
    let mut rig = Rig::new().await?;
    let sign_in = TheApp::new(AppSignInPurpose::SignIn, 1);
    let again = TheApp::new(AppSignInPurpose::Again, 1);
    let mut browser = Browser::default();

    let answer = rig.go(&mut browser, sign_in.start(), &rig.who).await?;
    assert_eq!(told(&sign_in, &answer)?, "no_account");

    let back = rig
        .at_provider(&mut browser, sign_in.start(), &rig.who)
        .await?;
    let state = back.split("state=").nth(1).context("no state")?;
    let denied = format!("http://localhost:8080{CALLBACK}?error=access_denied&state={state}");
    let answer = browser.follow(&rig.app, &denied).await?;
    assert_eq!(told(&sign_in, &answer)?, "cancelled");

    rig.connect(&rig.ana, &rig.who).await?;
    rig.who.logged_in_ago = 3600;
    let answer = rig.go(&mut browser, again.start(), &rig.who).await?;
    assert_eq!(told(&again, &answer)?, "not_fresh");

    let disabled = "UPDATE users SET disabled_at = now() WHERE id = $1::uuid";
    let ana = rig.ana.id.0.to_string();
    rig.db.run(disabled, &[&ana]).await?;
    let answer = rig.go(&mut browser, sign_in.start(), &rig.who).await?;
    assert_eq!(told(&sign_in, &answer)?, "account_disabled");

    assert_eq!(rig.count(WAITING).await?, 0);
    assert!(browser.cookies.kept.is_empty(), "{browser:?}");
    rig.db.close().await
}

fn told(app: &TheApp, answer: &crate::support::Answer) -> Result<String> {
    assert_eq!(answer.status, 303);
    assert_eq!(answer.headers["cache-control"], "no-store");
    let address = answer.headers["location"].to_str()?;
    app.hears(address)?.err().context("a code")
}

/// What was true when the person said yes may be over when the app comes.
#[tokio::test]
async fn whoever_was_shut_out_since_the_yes_is_not_let_in() -> Result<()> {
    let rig = Rig::new().await?;
    rig.connect(&rig.ana, &rig.who).await?;
    let mut app = TheApp::new(AppSignInPurpose::SignIn, 1);
    let ana = rig.ana.id.0.to_string();
    for (sql, why) in [
        (
            "UPDATE users SET disabled_at = now() WHERE id = $1::uuid",
            "account_disabled",
        ),
        (
            "DELETE FROM identities WHERE user_id = $1::uuid",
            "no_account",
        ),
    ] {
        let code = rig.to_code(&app, &rig.who).await?;
        rig.db.run(sql, &[&ana]).await?;
        let answer = rig.claims(&mut app, &code).await?;
        let end: serde_json::Value = answer.json()?;
        assert_eq!(end, json!({ "end": "refused", "why": why }));
        assert_eq!(rig.count(WAITING).await?, 0, "the code is used up");
        rig.db
            .run(
                "UPDATE users SET disabled_at = NULL WHERE id = $1::uuid",
                &[&ana],
            )
            .await?;
        assert!(rig.me(&mut app.window).await?.is_none());
    }
    rig.db.close().await
}

/// Without a session in the app, with an old one, or with one that has ended, there is nothing to connect to.
#[tokio::test]
async fn connecting_needs_a_recent_session_in_the_app() -> Result<()> {
    let rig = Rig::new().await?;
    let app = TheApp::of(&rig.ana, AppSignInPurpose::Link, 1);
    let as_it_is = "SELECT 1";
    let old = "UPDATE sessions SET created_at = now() - interval '16 minutes'";
    let ended = "DELETE FROM sessions";
    for (then, window) in [
        (as_it_is, &mut Browser::default()),
        (old, &mut app.window.clone()),
        (ended, &mut app.window.clone()),
    ] {
        let code = rig.to_code(&app, &rig.who).await?;
        rig.db.run(then, &[]).await?;
        rig.gets_nothing(window, app.brings(&code)).await?;
        assert_eq!(rig.count(WAITING).await?, 0, "{then}: the code is used up");
        let answer = window.get(&rig.app, CONNECT).await?;
        assert_eq!(answer.refused_as()?, (404, ApiErrorCode::NotFound));
    }
    rig.db.close().await
}

/// The server was started again with another provider, or with none, while a code was on its way.
#[tokio::test]
async fn a_code_of_a_provider_that_is_gone_is_used_up_too() -> Result<()> {
    let rig = Rig::new().await?;
    rig.connect(&rig.ana, &rig.who).await?;
    let app = TheApp::new(AppSignInPurpose::SignIn, 1);
    let mut browser = Browser::default();
    let code = rig.to_code(&app, &rig.who).await?;
    rig.db
        .run("UPDATE sso_app_sign_ins SET issuer = 'another'", &[])
        .await?;
    rig.gets_nothing(&mut browser, app.brings(&code)).await?;
    assert_eq!(rig.count(WAITING).await?, 0);

    let code = rig.to_code(&app, &rig.who).await?;
    let without = App::new(&rig.db);
    let answer = browser.post(&without, SESSION, app.brings(&code)).await?;
    let end: serde_json::Value = answer.json()?;
    assert_eq!(end, json!({ "end": "refused", "why": "expired" }));
    assert_eq!(rig.count(WAITING).await?, 0);
    rig.db.close().await
}

/// The server writes the address of the app. Nothing that a request says can be a part of another one.
#[tokio::test]
async fn the_address_of_the_app_is_nobodys_to_choose() -> Result<()> {
    let rig = Rig::new().await?;
    let app = TheApp::new(AppSignInPurpose::SignIn, 1);
    let mut browser = Browser::default();
    for (field, wrong) in [
        ("port", json!("49152@evil.test")),
        ("port", json!(80)),
        ("port", json!(70_000)),
        ("port", json!(null)),
        ("state", json!("x&code=y")),
        ("state", json!("")),
        ("challenge", json!("")),
        ("purpose", json!("invite")),
    ] {
        let mut start = app.start();
        start["app"][field] = wrong.clone();
        let answer = browser.post(&rig.app, START, start).await?;
        let refused = (400, ApiErrorCode::BadRequest);
        assert_eq!(answer.refused_as()?, refused, "{field} {wrong}");
    }
    assert!(browser.cookies.kept.is_empty(), "{browser:?}");
    rig.db.close().await
}
