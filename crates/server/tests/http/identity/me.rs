//! `/api/me`: one's own account.

use anyhow::Result;
use axum::http::{Method, StatusCode};
use zettel_api::{ApiErrorCode, Me, SessionDevice, SessionId, SessionInfo};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{PASSWORD, World};

use super::{cookie_from, is_signed_in, is_still_signed_in, sign_in};
use crate::support::App;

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
        call.send().await?.json()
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
