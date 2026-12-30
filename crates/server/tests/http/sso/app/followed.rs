//! Whoever signed in through the app loses their access within minutes as well, by each of the ways to know that they are
//! gone. What decides that is tested in `crates/db/tests/db/sso/asking`.

use anyhow::Result;
use axum::http::StatusCode;
use zettel_api::{AppSignInEnd, AppSignInPurpose};
use zettel_oidc_mock::{Ended, Persona};

use super::super::asking::Asking;
use super::super::logout::send;
use super::TheApp;

const REFUSED: &str = "SELECT subject FROM sso_refresh_tokens WHERE refused_at IS NOT NULL";
const TOKENS: &str = "SELECT subject FROM sso_refresh_tokens";

/// Somebody new, whose app has a session.
async fn comes_in(it: &Asking, name: &str) -> Result<(Persona, TheApp)> {
    let mut who = Persona::new(name);
    who.groups = vec!["family".to_owned()];
    it.0.provider.welcome(who.clone());
    let mut app = TheApp::new(AppSignInPurpose::SignIn, 1);
    let code = it.0.to_code(&app, &who).await?;
    let answer = it.0.claims(&mut app, &code).await?;
    assert_eq!(answer.json::<AppSignInEnd>()?, AppSignInEnd::SignedIn);
    Ok((who, app))
}

async fn is_out_after(it: &Asking, app: &TheApp, time: &str) -> Result<()> {
    it.asks_until("she is refused", async || {
        Ok(it.0.count(REFUSED).await? == 1)
    })
    .await?;
    let mut window = app.window.clone();
    it.asks_after(time, "the app is signed out", async || {
        Ok(!it.is_signed_in(&mut window).await?)
    })
    .await
}

#[tokio::test]
async fn a_refusal_ends_the_session_of_the_app() -> Result<()> {
    let it = Asking::new().await?;
    let mut dan = it.signs_in("dan", &["family"]).await?;
    let long_ago = "UPDATE sso_refresh_tokens SET signed_in_at = signed_in_at - interval '1 hour'";
    it.0.db.run(long_ago, &[]).await?;
    let (who, mut app) = comes_in(&it, "cy").await?;
    it.asks_about_everybody().await?;
    assert!(it.is_signed_in(&mut app.window).await?);
    it.0.provider.deactivate(&who);
    is_out_after(&it, &app, "6 minutes").await?;
    assert!(it.is_signed_in(&mut dan).await?);
    it.close().await
}

/// The session at the provider is that of the browser, which has none here. The app is all that ends.
#[tokio::test]
async fn the_word_of_the_provider_ends_the_app_for_good() -> Result<()> {
    let it = Asking::new().await?;
    let (who, mut app) = comes_in(&it, "cy").await?;
    it.asks_about_everybody().await?;
    it.0.provider.deactivate(&who);
    let token = it.0.provider.logout_token(Ended::AllOf(&who))?;
    let answer = send(&it.0.app, format!("logout_token={token}"), None).await?;
    assert_eq!(answer.status, StatusCode::NO_CONTENT);
    assert!(!it.is_signed_in(&mut app.window).await?);
    let suspended = "SELECT id::text FROM users WHERE disabled_by_provider";
    it.asks_until("she is refused", async || {
        Ok(it.0.count(REFUSED).await? == 1)
    })
    .await?;
    it.asks_after("1 minute", "her account is suspended", async || {
        Ok(it.0.count(suspended).await? == 1)
    })
    .await?;
    it.close().await
}

/// An account with a password is connected from the app. There is no session of the provider then, and the server can ask
/// about her from the yes on.
#[tokio::test]
async fn whoever_connects_from_the_app_is_asked_about() -> Result<()> {
    let it = Asking::new().await?;
    let who = it.0.who.clone();
    let mut app = TheApp::of(&it.0.ana, AppSignInPurpose::Link, 1);
    let code = it.0.to_code(&app, &who).await?;
    let answer = it.0.claims(&mut app, &code).await?;
    assert_eq!(answer.json::<AppSignInEnd>()?, AppSignInEnd::Asked);
    assert_eq!(it.0.count(TOKENS).await?, 0);
    let answer = it.0.say_yes(&mut app.window).await?;
    assert_eq!(answer.status, StatusCode::NO_CONTENT);
    assert_eq!(it.0.count(TOKENS).await?, 1);
    it.asks_about_everybody().await?;
    it.close().await
}
