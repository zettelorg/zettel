//! Who makes workspaces, as a client sees it. The rules themselves are tested with the database.

use anyhow::Result;
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, ChangeKey, InstanceRole};
use zettel_db::WorkspaceMakers;
use zettel_server::Config;
use zettel_test_support::fixtures::Actor;

use super::{send, world};
use crate::support::{Answer, App};

const LIMITED: (u16, ApiErrorCode) = (429, ApiErrorCode::RateLimited);

fn named(slug: &str) -> Value {
    json!({ "name": "Work", "slug": slug })
}

async fn make(app: &App, actor: &Actor, slug: &str) -> Result<Answer> {
    send(app, actor, Method::POST, "/api/workspaces", named(slug)).await
}

/// What the browser is told about making workspaces.
async fn told(app: &App, actor: &Actor) -> Result<Value> {
    let answer = app.call(Method::GET, "/api/session").cookie(actor);
    let answer: Value = answer.send().await?.json()?;
    Ok(answer["me"]["new_workspaces"].clone())
}

#[tokio::test]
async fn somebody_in_no_workspace_makes_their_own_until_the_limit() -> Result<()> {
    let (db, world, app) = world().await?;
    let ana = &world.outsider;
    for slug in ["one", "two", "three"] {
        assert_eq!(told(&app, ana).await?, json!({ "state": "allowed" }));
        assert_eq!(make(&app, ana, slug).await?.status, StatusCode::CREATED);
    }
    let reached = json!({ "state": "limit_reached", "limit": 3 });
    assert_eq!(told(&app, ana).await?, reached);
    let refused = make(&app, ana, "four").await?;
    assert_eq!(refused.refused_as()?, (409, ApiErrorCode::WorkspaceLimit));
    // The same in every answer that has the account.
    let renamed = send(
        &app,
        ana,
        Method::PATCH,
        "/api/me",
        json!({ "display_name": "Ana" }),
    );
    assert_eq!(renamed.await?.json::<Value>()?["new_workspaces"], reached);

    db.run(
        "UPDATE users SET disabled_at = now() WHERE display_name = 'Ana'",
        &[],
    )
    .await?;
    let refused = make(&app, ana, "five").await?;
    assert_eq!(refused.refused_as()?, (401, ApiErrorCode::Unauthenticated));
    db.close().await
}

#[tokio::test]
async fn where_only_admins_make_workspaces_everybody_is_told_so() -> Result<()> {
    let (db, world, _) = world().await?;
    let app = App::with_config(
        &db,
        Config {
            new_workspaces: WorkspaceMakers::Admins,
            ..Config::for_tests()
        },
    );
    let only_admins = json!({ "state": "only_admins" });
    assert_eq!(told(&app, &world.outsider).await?, only_admins);
    let refused = make(&app, &world.outsider, "work").await?;
    assert_eq!(
        refused.refused_as()?,
        (403, ApiErrorCode::WorkspacesByAdmins)
    );
    let root = &world.instance_admin;
    assert_eq!(told(&app, root).await?, json!({ "state": "allowed" }));
    assert_eq!(make(&app, root, "work").await?.status, StatusCode::CREATED);
    db.close().await
}

/// Requests that are refused count too: each says whether there is a workspace with an address.
#[tokio::test]
async fn nobody_tries_out_addresses_for_long() -> Result<()> {
    let (db, world, app) = world().await?;
    let ana = &world.outsider;
    let mut tried = 0;
    let limited = loop {
        let answer = make(&app, ana, "a").await?;
        if answer.refused_as()? != (409, ApiErrorCode::SlugTaken) {
            break answer;
        }
        tried += 1;
        assert!(tried < 20, "nothing stops it");
    };
    assert_eq!(limited.refused_as()?, LIMITED);
    assert!(limited.headers.contains_key(header::RETRY_AFTER));
    assert!(
        tried >= 5,
        "a typing error or two must not stop anybody: {tried}"
    );
    // Admins of the server have no limit on how many, and this one all the same. It is theirs alone.
    let ben = Actor::create(db.pool(), "Ben", InstanceRole::User).await?;
    assert_eq!(make(&app, &ben, "bens").await?.status, StatusCode::CREATED);
    db.close().await
}

/// The answer got lost, and the browser asks again by itself. That it asks too often is no reason not to say so.
#[tokio::test]
async fn whoever_asks_again_learns_that_it_was_made() -> Result<()> {
    let (db, world, app) = world().await?;
    let ana = &world.outsider;
    let key = ChangeKey::generate();
    let ask = async || {
        let call = app.call(Method::POST, "/api/workspaces").cookie(ana);
        call.key(key).json(named("work").to_string()).send().await
    };
    assert_eq!(ask().await?.status, StatusCode::CREATED);
    for _ in 0..8 {
        assert_eq!(ask().await?.refused_as()?, (409, ApiErrorCode::AlreadyDone));
    }
    let made = "SELECT slug FROM workspaces WHERE created_by = $1::uuid";
    let made = db.texts(made, &[&ana.id.0.to_string()]).await?;
    assert_eq!(made.len(), 1);
    db.close().await
}
