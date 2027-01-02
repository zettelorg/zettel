//! `/api/me`: one's own account.

use anyhow::Result;
use axum::http::{Method, StatusCode, header};
use serde_json::json;
use zettel_api::{
    ApiErrorCode, ChangeKey, Me, SessionDevice, SessionId, SessionInfo, SessionList, TokenScope,
};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, PASSWORD, World};

use super::{busy_and_not, cookie_from, is_signed_in, is_still_signed_in, sign_in};
use crate::support::{Answer, App};

#[tokio::test]
async fn a_new_name_is_stored_and_answered() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let app = App::new(&db);
    let call = app.call(Method::PATCH, "/api/me").cookie(&world.both);
    let me: Me = call
        .json(r#"{"display_name":" Ana Smith "}"#)
        .send()
        .await?
        .json()?;
    assert_eq!(me.display_name.as_str(), "Ana Smith");
    assert_eq!(me.user_id, world.both.id);
    db.close().await
}

#[tokio::test]
async fn sessions_can_be_seen_and_ended() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let app = App::new(&db);
    let ana = &world.both;
    let second = cookie_from(&sign_in(&app, &ana.email, PASSWORD).await?)?;
    let list = async || -> Result<Vec<SessionInfo>> {
        let call = app.call(Method::GET, "/api/me/sessions").cookie(ana);
        Ok(call.send().await?.json::<SessionList>()?.items)
    };
    let sessions = list().await?;
    let devices: Vec<_> = sessions.iter().map(|one| one.device).collect();
    assert_eq!(devices, [SessionDevice::Other, SessionDevice::This]);
    assert_eq!(sessions[1].id, ana.session);

    let end = async |id: SessionId| {
        let uri = format!("/api/me/sessions/{}", id.0);
        app.call(Method::DELETE, &uri).cookie(ana).send().await
    };
    let foreign = end(world.outsider.session).await?;
    let unknown = end(SessionId::generate()).await?;
    assert_eq!(foreign.refused_as()?, (404, ApiErrorCode::NotFound));
    assert_eq!(foreign.body, unknown.body);
    assert!(is_still_signed_in(&app, &world.outsider).await?);
    assert_eq!(end(sessions[0].id).await?.status, StatusCode::NO_CONTENT);
    assert!(!is_signed_in(&app, &second).await?);

    let third = cookie_from(&sign_in(&app, &ana.email, PASSWORD).await?)?;
    let others = app.call(Method::DELETE, "/api/me/sessions").cookie(ana);
    assert_eq!(others.send().await?.status, StatusCode::NO_CONTENT);
    assert!(!is_signed_in(&app, &third).await?);
    assert_eq!(list().await?.len(), 1);
    assert_eq!(end(ana.session).await?.status, StatusCode::NO_CONTENT);
    assert!(!is_still_signed_in(&app, ana).await?);
    db.close().await
}

async fn change_password(app: &App, by: &Actor, current: &str, new: &str) -> Result<Answer> {
    let body = json!({ "current": current, "new": new }).to_string();
    let call = app.call(Method::PUT, "/api/me/password").cookie(by);
    call.json(body).send().await
}

#[tokio::test]
async fn a_new_password_needs_the_old_one_and_ends_the_other_sessions() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let app = App::new(&db);
    let ana = &world.outsider;
    let second = cookie_from(&sign_in(&app, &ana.email, PASSWORD).await?)?;
    let links = "SELECT count(*)::text FROM password_resets";

    let wrong = change_password(&app, ana, "wrong horse", "battery staple").await?;
    let refused = wrong.refused_as()?;
    assert_eq!(refused, (401, ApiErrorCode::InvalidCredentials));
    assert!(is_signed_in(&app, &second).await?);
    assert_eq!(db.texts(links, &[]).await?, [Some("1".to_owned())]);
    assert_eq!(sign_in(&app, &ana.email, PASSWORD).await?.status, 200);

    let done = change_password(&app, ana, PASSWORD, "battery staple").await?;
    assert_eq!(done.status, StatusCode::NO_CONTENT);
    assert!(!is_signed_in(&app, &second).await?);
    // This browser gets a new cookie, and a copy of the old one is worth nothing.
    assert!(is_signed_in(&app, &cookie_from(&done)?).await?);
    assert!(!is_still_signed_in(&app, ana).await?);
    assert_eq!(db.texts(links, &[]).await?, [Some("0".to_owned())]);
    assert_eq!(sign_in(&app, &ana.email, PASSWORD).await?.status, 401);
    let new = sign_in(&app, &ana.email, "battery staple").await?;
    assert_eq!(new.status, StatusCode::OK);
    db.close().await
}

#[tokio::test]
async fn the_11th_wrong_current_password_has_to_wait_for_this_account_only() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let app = App::new(&db);
    let (ana, ben) = (&world.a.owner, &world.a.admin);
    for _ in 0..10 {
        let wrong = change_password(&app, ana, "wrong horse", "battery staple").await?;
        assert_eq!(wrong.refused_as()?.0, 401);
    }
    let refused = change_password(&app, ana, PASSWORD, "battery staple").await?;
    assert_eq!(refused.refused_as()?, (429, ApiErrorCode::RateLimited));
    assert!(refused.headers.contains_key(header::RETRY_AFTER));
    let other = change_password(&app, ben, "wrong horse", "battery staple").await?;
    assert_eq!(other.refused_as()?.0, 401);
    db.close().await
}

/// A token that leaks must not be able to take the account over.
#[tokio::test]
async fn an_api_token_may_do_nothing_here() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let app = App::new(&db);
    let ana = &world.a.owner;
    let token = world.a.api_token(&db, ana, TokenScope::Admin).await?;
    for (method, uri) in [
        (Method::PATCH, "/api/me".to_owned()),
        (Method::DELETE, "/api/me".to_owned()),
        (Method::GET, "/api/me/deletion".to_owned()),
        (Method::PUT, "/api/me/password".to_owned()),
        (Method::GET, "/api/me/sessions".to_owned()),
        (Method::DELETE, "/api/me/sessions".to_owned()),
        (
            Method::DELETE,
            format!("/api/me/sessions/{}", ana.session.0),
        ),
    ] {
        let call = app.call(method, &uri);
        let call = call.header(header::AUTHORIZATION, format!("Bearer {token}"));
        let answer = call.send().await?;
        assert_eq!(
            answer.refused_as()?,
            (403, ApiErrorCode::Forbidden),
            "{uri}"
        );
    }
    assert!(is_still_signed_in(&app, ana).await?);
    db.close().await
}

/// Whoever holds a stolen session could otherwise try again for as long as the server is busy.
#[tokio::test]
async fn an_attempt_counts_here_even_if_the_server_is_too_busy_to_check_it() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let (busy, app) = busy_and_not(&db);
    let ana = &world.both;
    for _ in 0..10 {
        let answer = change_password(&busy, ana, PASSWORD, "battery staple").await?;
        assert_eq!(answer.refused_as()?, (429, ApiErrorCode::RateLimited));
    }
    let answer = change_password(&app, ana, PASSWORD, "battery staple").await?;
    assert_eq!(answer.refused_as()?, (429, ApiErrorCode::RateLimited));
    db.close().await
}

/// The browser is signed out with it, the request is not done twice, and the address can have a new account.
#[tokio::test]
async fn whoever_deletes_their_account_is_out_and_the_second_request_says_so() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let app = App::new(&db);
    let ana = &world.outsider;
    let old = "UPDATE sessions SET created_at = now() - interval '1 hour' WHERE user_id = $1::uuid";
    db.run(old, &[&ana.id.0.to_string()]).await?;
    let stale = app.call(Method::DELETE, "/api/me").cookie(ana).send();
    let stale = stale.await?.refused_as()?;
    assert_eq!(stale, (403, ApiErrorCode::Reauthenticate));

    let fresh = cookie_from(&sign_in(&app, &ana.email, PASSWORD).await?)?;
    let key = ChangeKey::generate();
    let delete = || {
        let call = app.call(Method::DELETE, "/api/me").key(key);
        call.header(header::COOKIE, fresh.clone()).send()
    };
    assert_eq!(delete().await?.status, StatusCode::NO_CONTENT);
    assert!(!is_signed_in(&app, &fresh).await?);
    assert!(!is_still_signed_in(&app, ana).await?);
    assert_eq!(
        delete().await?.refused_as()?,
        (409, ApiErrorCode::AlreadyDone)
    );
    assert_eq!(sign_in(&app, &ana.email, PASSWORD).await?.status, 401);

    let with = json!({ "email": ana.email, "display_name": "Ana", "password": PASSWORD });
    let account = json!({ "kind": "new", "with": with });
    let invited = json!({ "token": world.a.invite_token, "account": account });
    let accept = app.call(Method::POST, "/api/auth/invites/accept");
    let accepted = accept.json(invited.to_string()).send().await?;
    assert_eq!(accepted.status, StatusCode::OK);
    let again = sign_in(&app, &ana.email, PASSWORD).await?.json::<Me>()?;
    assert_ne!(again.user_id, ana.id, "it is another account");
    db.close().await
}
