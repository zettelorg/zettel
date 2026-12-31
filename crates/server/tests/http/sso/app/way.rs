//! The way that ends with a session in the app.

use anyhow::{Context as _, Result};
use axum::http::{StatusCode, header};
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, AppSignInEnd, AppSignInPurpose, NewAccounts, SsoRedirect};
use zettel_oidc_mock::Persona;

use super::super::rig::{Browser, CONNECT, Rig, START, landed};
use super::{QUESTION, SESSIONS, TheApp, WAITING};

/// The browser has a session of its own, of somebody else.
#[tokio::test]
async fn the_app_gets_a_session_and_that_of_the_browser_stays_as_it_is() -> Result<()> {
    let rig = Rig::new().await?;
    rig.connect(&rig.ana, &rig.who).await?;
    let mut app = TheApp::new(AppSignInPurpose::SignIn, 1);
    let mut browser = Browser::of(&rig.root);
    let of_the_browser = "SELECT (to_jsonb(s) - 'last_seen_at')::text FROM sessions s ORDER BY id";
    let (cookies, rows) = (
        browser.cookies.kept.clone(),
        rig.db.texts(of_the_browser, &[]).await?,
    );

    let answer = rig.go(&mut browser, app.start(), &rig.who).await?;
    assert_eq!(landed(&answer)?, "/app-sign-in/question");
    let mut question: Value = browser.get(&rig.app, QUESTION).await?.json()?;
    let id = question["id"].take();
    assert_eq!(
        question,
        json!({ "id": null, "purpose": "sign_in", "provider": "authentik", "who": "ana@example.org" })
    );
    let yes = json!({ "id": id, "answer": "yes" });
    let answer = browser.post(&rig.app, QUESTION, yes).await?;
    let url: Value = answer.json()?;
    let code = app.hears(url["url"].as_str().context("no address")?)?;
    let code = code.ok().context("no code")?;

    // No session before the app comes for it, and none for the browser at all.
    assert_eq!(rig.db.texts(of_the_browser, &[]).await?, rows);
    assert_eq!(browser.cookies.kept, cookies, "nothing is left behind");

    let answer = rig.claims(&mut app, &code).await?;
    assert_eq!(answer.json::<AppSignInEnd>()?, AppSignInEnd::SignedIn);
    let me = rig.me(&mut app.window).await?.context("signed in")?;
    assert_eq!(me.user_id, rig.ana.id);
    assert_eq!(rig.count(SESSIONS).await?, rows.len() + 1);
    assert_eq!(rig.count(WAITING).await?, 0);
    let me = rig.me(&mut browser).await?.context("signed in")?;
    assert_eq!(me.user_id, rig.root.id);
    assert_eq!(browser.cookies.kept, cookies);
    rig.db.close().await
}

/// It is what the proof is for: a session that began without a new login opens no change to the ways in.
#[tokio::test]
async fn proving_who_they_are_again_takes_the_place_of_the_session_in_the_app() -> Result<()> {
    let rig = Rig::new().await?;
    rig.connect(&rig.ana, &rig.who).await?;
    let mut app = TheApp::new(AppSignInPurpose::SignIn, 1);
    let code = rig.to_code(&app, &rig.who).await?;
    rig.claims(&mut app, &code).await?;
    let connection = "/api/me/sign-in/oidc";
    let answer = app.window.delete(&rig.app, connection).await?;
    assert_eq!(answer.status, StatusCode::FORBIDDEN);

    let mut again = TheApp {
        window: app.window.clone(),
        ..TheApp::new(AppSignInPurpose::Again, 2)
    };
    let sessions = rig.count(SESSIONS).await?;
    let mut browser = Browser::default();
    let answer = browser.post(&rig.app, START, again.start()).await?;
    let SsoRedirect { url } = answer.json()?;
    assert!(url.contains("max_age=30"), "{url}");
    let code = rig.to_code(&again, &rig.who).await?;
    let answer = rig.claims(&mut again, &code).await?;
    assert_eq!(answer.json::<AppSignInEnd>()?, AppSignInEnd::SignedIn);
    assert_eq!(rig.count(SESSIONS).await?, sessions);
    assert!(rig.me(&mut app.window).await?.is_none(), "it was replaced");
    let answer = again.window.delete(&rig.app, connection).await?;
    assert_eq!(answer.status, StatusCode::NO_CONTENT, "{answer:?}");
    rig.db.close().await
}

/// The browser is signed in as somebody else, which has nothing to do with it.
#[tokio::test]
async fn connecting_is_for_the_account_in_the_app_and_is_asked_there() -> Result<()> {
    let rig = Rig::new().await?;
    let mut app = TheApp::of(&rig.ana, AppSignInPurpose::Link, 1);
    let mut browser = Browser::of(&rig.root);
    let question = rig.to_question(&app, &mut browser, &rig.who).await?;
    assert_eq!(question.purpose, AppSignInPurpose::Link);
    assert_eq!(question.who.as_deref(), Some("ana@example.test"));
    let url = rig.answer(&mut browser, &question, "yes").await?;
    let code = app.hears(&url)?.ok().context("no code")?;
    let answer = rig.claims(&mut app, &code).await?;
    assert_eq!(answer.json::<AppSignInEnd>()?, AppSignInEnd::Asked);
    let identities = "SELECT user_id::text FROM identities";
    assert_eq!(rig.count(identities).await?, 0, "not before the yes there");

    let asked: Value = app.window.get(&rig.app, CONNECT).await?.json()?;
    assert_eq!(
        (
            &asked["kind"],
            &asked["provider_email"],
            &asked["account_email"]
        ),
        (
            &json!("link"),
            &json!("ana@example.test"),
            &json!("ana@example.org")
        )
    );
    let answer = rig.say_yes(&mut app.window).await?;
    assert_eq!(answer.status, StatusCode::NO_CONTENT);
    let ana = rig.ana.id.0.to_string();
    assert_eq!(rig.db.texts(identities, &[]).await?, [Some(ana)]);
    rig.db.close().await
}

/// Neither an account nor a session is there before the app has come.
#[tokio::test]
async fn somebody_new_gets_their_account_with_the_session() -> Result<()> {
    let rig = Rig::with(|config| {
        if let Some(sso) = &mut config.sso {
            sso.new_accounts = NewAccounts::Anyone;
        }
    })
    .await?;
    let mut app = TheApp::new(AppSignInPurpose::SignIn, 1);
    let cy = Persona::new("cy");
    let accounts = "SELECT id::text FROM users";
    let before = rig.count(accounts).await?;
    let mut browser = Browser::default();
    let question = rig.to_question(&app, &mut browser, &cy).await?;
    assert_eq!(question.who.as_deref(), Some("cy@example.test"));
    let url = rig.answer(&mut browser, &question, "yes").await?;
    assert_eq!(rig.count(accounts).await?, before);
    let code = app.hears(&url)?.ok().context("no code")?;
    let answer = rig.claims(&mut app, &code).await?;
    assert_eq!(answer.json::<AppSignInEnd>()?, AppSignInEnd::SignedIn);
    let me = rig.me(&mut app.window).await?.context("signed in")?;
    assert_eq!(me.email.as_str(), "cy@example.test");
    assert_eq!(rig.count(accounts).await?, before + 1);
    rig.db.close().await
}

/// The answer to a yes is the one time that the code is told, and only the browser with the question gets that.
#[tokio::test]
async fn nobody_can_ask_how_an_attempt_stands() -> Result<()> {
    let rig = Rig::new().await?;
    rig.connect(&rig.ana, &rig.who).await?;
    let app = TheApp::new(AppSignInPurpose::SignIn, 1);
    let mut browser = Browser::default();
    let question = rig.to_question(&app, &mut browser, &rig.who).await?;
    let copy = browser.clone();
    // Somebody who made the attempt and sent its address to another person: they know all that the app knows.
    let mut sender = app.window.clone();
    let answer = sender.get(&rig.app, QUESTION).await?;
    assert_eq!(answer.status, StatusCode::NOT_FOUND);
    let start = app.start();
    let challenge = start["app"]["challenge"].as_str().context("no challenge")?;
    let known = format!("{QUESTION}?state={}&challenge={challenge}", app.state);
    let known = rig.app.get(&known).await?;
    let of_none = format!("{QUESTION}?state=none&challenge={challenge}");
    let of_none = rig.app.get(&of_none).await?;
    // Neither is a name that the route takes, and it says the same about an attempt that nobody has made.
    assert_eq!(known.refused_as()?, (400, ApiErrorCode::BadRequest));
    assert_eq!((known.status, known.body), (of_none.status, of_none.body));

    let yes = json!({ "id": question.id, "answer": "yes" });
    let answer = browser.post(&rig.app, QUESTION, yes.clone()).await?;
    assert_eq!(answer.headers[header::CACHE_CONTROL], "no-store");
    for mut late in [browser, copy, sender] {
        let answer = late.get(&rig.app, QUESTION).await?;
        assert_eq!(answer.status, StatusCode::NOT_FOUND);
        let answer = late.post(&rig.app, QUESTION, yes.clone()).await?;
        assert_eq!(answer.status, StatusCode::NOT_FOUND);
    }
    rig.db.close().await
}
