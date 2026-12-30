//! The provider ends its session: so does what the app has of it, or was about to get.

use anyhow::{Context as _, Result, ensure};
use axum::http::{Method, StatusCode};
use zettel_api::{ApiErrorCode, AppSignInPurpose};
use zettel_oidc_mock::Ended;

use super::super::rig::{Browser, Rig};
use super::{QUESTION, TheApp, WAITING};

async fn logs_out_there(rig: &Rig) -> Result<()> {
    let token = rig.provider.logout_token(Ended::SessionOf(&rig.who))?;
    let call = (rig.app).call_from_anywhere(Method::POST, "/api/auth/sso/oidc/logout");
    let answer = call.form(format!("logout_token={token}")).send().await?;
    ensure!(answer.status == StatusCode::NO_CONTENT, "{answer:?}");
    Ok(())
}

#[tokio::test]
async fn a_session_that_the_app_got_this_way_ends_with_that_of_the_provider() -> Result<()> {
    let rig = Rig::new().await?;
    rig.connect(&rig.ana, &rig.who).await?;
    let mut app = TheApp::new(AppSignInPurpose::SignIn, 1);
    let code = rig.to_code(&app, &rig.who).await?;
    rig.claims(&mut app, &code).await?;
    assert!(rig.me(&mut app.window).await?.is_some());
    logs_out_there(&rig).await?;
    assert!(rig.me(&mut app.window).await?.is_none());
    rig.db.close().await
}

#[tokio::test]
async fn a_logout_before_the_app_has_come_leaves_nothing_to_come_for() -> Result<()> {
    let rig = Rig::new().await?;
    rig.connect(&rig.ana, &rig.who).await?;
    let mut app = TheApp::new(AppSignInPurpose::SignIn, 1);

    let mut browser = Browser::default();
    rig.to_question(&app, &mut browser, &rig.who).await?;
    logs_out_there(&rig).await?;
    let answer = browser.get(&rig.app, QUESTION).await?;
    assert_eq!(answer.refused_as()?, (404, ApiErrorCode::NotFound));

    let code = rig.to_code(&app, &rig.who).await?;
    logs_out_there(&rig).await?;
    assert_eq!(rig.count(WAITING).await?, 0);
    let brought = app.brings(&code);
    rig.gets_nothing(&mut app.window, brought).await?;
    rig.db.close().await
}

/// The browser was told where to go, and the app has ended meanwhile. The minute goes by, and nobody was ever
/// signed in.
#[tokio::test]
async fn a_code_that_nobody_brings_leaves_no_session() -> Result<()> {
    let rig = Rig::new().await?;
    rig.connect(&rig.ana, &rig.who).await?;
    let app = TheApp::new(AppSignInPurpose::SignIn, 1);
    rig.to_code(&app, &rig.who).await?;
    let sessions = "SELECT session_id::text FROM sso_sessions";
    assert_eq!(rig.count(sessions).await?, 0);
    let answers = rig.db.texts(WAITING, &[]).await?;
    answers.first().context("no answer")?;
    let over = "UPDATE sso_app_sign_ins SET expires_at = now()";
    rig.db.run(over, &[]).await?;
    zettel_db::Db::from_pool(rig.db.pool().clone())
        .clean_up()
        .await;
    assert_eq!(rig.count(WAITING).await?, 0);
    assert_eq!(rig.count(sessions).await?, 0);
    rig.db.close().await
}
