//! API tokens, from the outside.

use anyhow::Result;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, ApiToken, CreatedApiToken};

use super::{send, send_with_token, uri, world};

#[tokio::test]
async fn the_secret_is_shown_once_and_does_what_its_scope_says() -> Result<()> {
    let (db, world, app) = world().await?;
    let (a, admin) = (&world.a, &world.a.admin);
    let tokens = uri(a, "/tokens");
    let new = |scope: &str| json!({ "name": scope, "scope": scope, "lifetime": "month" });
    let mut made = Vec::new();
    for scope in ["read", "admin"] {
        let answer = send(&app, admin, Method::POST, &tokens, new(scope)).await?;
        assert_eq!(answer.status, StatusCode::CREATED);
        made.push(answer.json::<CreatedApiToken>()?);
    }
    let [read, all] = made.as_slice() else {
        anyhow::bail!("not two");
    };
    assert_ne!(read.secret.expose(), all.secret.expose());
    let list = send(&app, admin, Method::GET, &tokens, Value::Null).await?;
    let text = String::from_utf8(list.body.to_vec())?;
    for token in &made {
        assert!(token.secret.expose().ends_with(&token.token.last_four));
        assert!(
            !text.contains(token.secret.expose()),
            "the list shows it again"
        );
    }
    assert_eq!(
        list.json::<Vec<ApiToken>>()?,
        [all.token.clone(), read.token.clone()]
    );

    let groups = uri(a, "/groups");
    let name = json!({ "name": "Made by a program" });
    let secret = read.secret.expose();
    let seen = send_with_token(&app, secret, Method::GET, &groups, Value::Null).await?;
    assert_eq!(seen.status, StatusCode::OK);
    let refused = send_with_token(&app, secret, Method::POST, &groups, name.clone()).await?;
    assert_eq!(refused.refused_as()?, (403, ApiErrorCode::Forbidden));
    let secret = all.secret.expose();
    let written = send_with_token(&app, secret, Method::POST, &groups, name).await?;
    assert_eq!(written.status, StatusCode::CREATED);

    // Its owner is no admin any more, and then it is revoked.
    let path = uri(a, &format!("/members/{}", admin.id.0));
    let member = json!({ "role": "member" });
    send(&app, &a.owner, Method::PATCH, &path, member).await?;
    let invites = uri(a, "/invites");
    let demoted = send_with_token(&app, secret, Method::GET, &invites, Value::Null).await?;
    assert_eq!(demoted.refused_as()?, (403, ApiErrorCode::Forbidden));
    let own = format!("{tokens}/{}", all.token.id.0);
    let revoked = send(&app, admin, Method::DELETE, &own, Value::Null).await?;
    assert_eq!(revoked.status, StatusCode::NO_CONTENT);
    let after = send_with_token(&app, secret, Method::GET, &groups, Value::Null).await?;
    assert_eq!(after.refused_as()?, (401, ApiErrorCode::Unauthenticated));
    db.close().await
}

#[tokio::test]
async fn a_member_makes_no_admin_token_and_revokes_no_token_of_another() -> Result<()> {
    let (db, world, app) = world().await?;
    let tokens = uri(&world.a, "/tokens");
    let new = json!({ "name": "All", "scope": "admin", "lifetime": "week" });
    let refused = send(&app, &world.a.member, Method::POST, &tokens, new).await?;
    assert_eq!(refused.refused_as()?, (403, ApiErrorCode::Forbidden));
    let of_member = format!("{tokens}/{}", world.a.token.0);
    let unknown = send(
        &app,
        &world.a.owner,
        Method::DELETE,
        &of_member,
        Value::Null,
    )
    .await?;
    assert_eq!(unknown.refused_as()?, (404, ApiErrorCode::NotFound));
    db.close().await
}
