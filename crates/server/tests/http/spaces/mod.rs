//! Spaces, as a client sees them. What each person may do is tested with the database, in
//! `crates/db/tests/db/access`.

use anyhow::Result;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_api::{AccessLevel, ApiErrorCode, Space, SpaceSharing};
use zettel_test_support::fixtures::PageWorld;

use crate::support::App;
use crate::tenancy::{send, uri, world};

#[tokio::test]
async fn a_space_is_made_shared_and_deleted() -> Result<()> {
    let (db, world, app) = world().await?;
    let (admin, member) = (&world.a.admin, &world.a.member);
    let spaces = uri(&world.a, "/spaces");
    let new = json!({ "name": "Kitchen", "icon": "🌱", "everyone": null });
    let made = send(&app, admin, Method::POST, &spaces, new).await?;
    assert_eq!(made.status, StatusCode::CREATED);
    let made: Space = made.json()?;
    assert_eq!(made.level, AccessLevel::Full);
    let one = format!("{spaces}/{}", made.id.0);
    let access = format!("{one}/access");

    let list = async |app: &App| -> Result<Vec<Space>> {
        send(app, member, Method::GET, &spaces, Value::Null)
            .await?
            .json()
    };
    assert_eq!(list(&app).await?, []);
    let who = json!({ "kind": "user", "user_id": member.id });
    let set = json!({ "grantee": who, "change": { "change": "set", "level": "view" } });
    let shared = send(&app, admin, Method::PUT, &access, set).await?;
    assert_eq!(shared.status, StatusCode::NO_CONTENT);
    assert_eq!(list(&app).await?.len(), 1);
    let sharing = send(&app, member, Method::GET, &access, Value::Null).await?;
    assert_eq!(sharing.json::<SpaceSharing>()?.entries.len(), 2);

    let remove = json!({ "grantee": who, "change": { "change": "remove" } });
    send(&app, admin, Method::PUT, &access, remove).await?;
    assert_eq!(list(&app).await?, []);
    let hidden = send(&app, member, Method::GET, &access, Value::Null).await?;
    assert_eq!(hidden.refused_as()?, (404, ApiErrorCode::NotFound));
    let last = json!({ "grantee": { "kind": "user", "user_id": admin.id }, "change": { "change": "remove" } });
    let last = send(&app, admin, Method::PUT, &access, last).await?;
    assert_eq!(last.refused_as()?, (409, ApiErrorCode::LastFullAccess));
    let deleted = send(&app, admin, Method::DELETE, &one, Value::Null).await?;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    db.close().await
}

/// A form puts the message next to the field that is named.
#[tokio::test]
async fn a_bad_name_or_icon_of_a_space_is_named() -> Result<()> {
    let (db, world, app) = world().await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let one = uri(&world.a, &format!("/spaces/{}", pages.team.id.0));
    for (field, edit) in [
        ("name", json!({ "edit": "rename", "name": " " })),
        ("icon", json!({ "edit": "set_icon", "icon": "x" })),
    ] {
        let refused = send(&app, &world.a.owner, Method::PATCH, &one, edit).await?;
        assert_eq!(refused.refused_as()?, (400, ApiErrorCode::BadRequest));
        assert_eq!(refused.error()?.field.as_deref(), Some(field));
    }
    let spaces = uri(&world.a, "/spaces");
    for (field, new) in [
        (
            "name",
            json!({ "name": " ", "icon": null, "everyone": "edit" }),
        ),
        (
            "icon",
            json!({ "name": "Kitchen", "icon": "x", "everyone": "edit" }),
        ),
    ] {
        let refused = send(&app, &world.a.admin, Method::POST, &spaces, new).await?;
        assert_eq!(refused.refused_as()?, (400, ApiErrorCode::BadRequest));
        assert_eq!(refused.error()?.field.as_deref(), Some(field));
    }
    db.close().await
}

/// The same answer for the one that is there and hidden, and for one that is not there.
#[tokio::test]
async fn a_hidden_space_cannot_be_told_from_none() -> Result<()> {
    let (db, world, app) = world().await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let order = |to: &str, space_id: String| json!({ "edit": "reorder", "order": { "to": to, "space_id": space_id } });
    let nowhere = zettel_api::SpaceId::generate().0.to_string();
    let hidden = pages.closed.id.0.to_string();
    let team = uri(&world.a, &format!("/spaces/{}", pages.team.id.0));
    let mut bodies = Vec::new();
    for id in [&hidden, &nowhere] {
        for to in ["before", "after"] {
            let body = order(to, id.clone());
            let refused = send(&app, &world.a.owner, Method::PATCH, &team, body).await?;
            assert_eq!(refused.status, StatusCode::BAD_REQUEST);
            bodies.push(refused.body);
        }
    }
    bodies.dedup();
    assert_eq!(bodies.len(), 1, "{bodies:?}");
    for (method, rest, body) in [
        (Method::GET, "/access", Value::Null),
        (Method::DELETE, "", Value::Null),
        (Method::PATCH, "", json!({ "edit": "clear_icon" })),
    ] {
        let mut answers = Vec::new();
        for id in [&hidden, &nowhere] {
            let one = uri(&world.a, &format!("/spaces/{id}{rest}"));
            let answer = send(&app, &world.a.owner, method.clone(), &one, body.clone()).await?;
            assert_eq!(answer.refused_as()?, (404, ApiErrorCode::NotFound));
            answers.push(answer.body);
        }
        assert_eq!(answers[0], answers[1]);
    }
    db.close().await
}
