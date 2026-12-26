//! Claiming a new server.

use anyhow::Result;
use axum::http::{Method, StatusCode};
use serde_json::json;
use zettel_api::{ApiErrorCode, InstanceRole, Me, SetupToken};
use zettel_db::{Db, SecretHash, SetupState};
use zettel_test_support::TestDb;

use super::{cookie_from, is_signed_in, sign_in};
use crate::support::{Answer, App};

/// An unclaimed server that waits for the token of these bytes.
async fn unclaimed(random: [u8; 32]) -> Result<TestDb> {
    let test_db = TestDb::new().await?;
    let token = SecretHash::of(&SetupToken::from_bytes(&random));
    let db = Db::from_pool(test_db.pool().clone());
    assert_eq!(db.replace_setup_token(&token).await?, SetupState::Unclaimed);
    Ok(test_db)
}

async fn claim(app: &App, random: [u8; 32], email: &str) -> Result<Answer> {
    let body = json!({
        "token": SetupToken::from_bytes(&random).expose(),
        "email": email,
        "display_name": "Ana",
        "password": "correct horse",
        "workspace_name": "Smith Family",
    });
    let call = app.call(Method::POST, "/api/setup");
    call.json(body.to_string()).send().await
}

#[tokio::test]
async fn the_first_admin_is_signed_in_and_can_sign_in_again() -> Result<()> {
    let db = unclaimed([1; 32]).await?;
    let app = App::new(&db);
    let answer = claim(&app, [1; 32], "ana@example.org").await?;
    assert_eq!(answer.status, StatusCode::CREATED);
    let me: Me = answer.json()?;
    assert_eq!(me.instance_role, InstanceRole::Admin);
    assert_eq!(me.workspaces.len(), 1);
    assert!(is_signed_in(&app, &cookie_from(&answer)?).await?);
    let again = sign_in(&app, "ana@example.org", "correct horse").await?;
    assert_eq!(again.json::<Me>()?, me);

    let late = claim(&app, [1; 32], "ben@example.org").await?;
    assert_eq!(late.refused_as()?, (409, ApiErrorCode::Conflict));
    db.close().await
}

#[tokio::test]
async fn a_wrong_token_does_not_open_the_server() -> Result<()> {
    let db = unclaimed([1; 32]).await?;
    let app = App::new(&db);
    let wrong = claim(&app, [2; 32], "eve@example.org").await?;
    assert_eq!(wrong.refused_as()?, (410, ApiErrorCode::LinkInvalid));
    let state = app.get("/api/session").await?;
    assert_eq!(&state.body[..], br#"{"state":"setup_required"}"#);
    db.close().await
}

#[tokio::test]
async fn only_the_right_token_costs_a_password_hash() -> Result<()> {
    let db = unclaimed([1; 32]).await?;
    let app = App::that_cannot_hash(&db);
    let wrong = claim(&app, [2; 32], "eve@example.org").await?;
    assert_eq!(wrong.refused_as()?, (410, ApiErrorCode::LinkInvalid));
    let right = claim(&app, [1; 32], "ana@example.org").await?;
    assert_eq!(right.refused_as()?, (429, ApiErrorCode::RateLimited));

    let done = claim(&App::new(&db), [1; 32], "ana@example.org").await?;
    assert_eq!(done.status, StatusCode::CREATED);
    let used = claim(&app, [1; 32], "eve@example.org").await?;
    assert_eq!(used.refused_as()?, (409, ApiErrorCode::Conflict));
    db.close().await
}
