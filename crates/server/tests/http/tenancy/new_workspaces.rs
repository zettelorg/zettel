//! Who makes workspaces, as a client sees it. The rules themselves are tested with the database.

use anyhow::Result;
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use zettel_api::{AdminWorkspaceList, ApiErrorCode, ChangeKey};
use zettel_db::WorkspaceMakers;
use zettel_server::Config;
use zettel_test_support::fixtures::{Actor, PageWorld, PublicWorld};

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
    let ben = &world.b.member;
    assert_eq!(make(&app, ben, "bens").await?.status, StatusCode::CREATED);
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

/// A way around the limit, as a client would go it: Ana invites an address that nobody checks.
#[tokio::test]
async fn the_limit_holds_for_whoever_ana_invites() -> Result<()> {
    let (db, world, app) = world().await?;
    let own: Value = make(&app, &world.outsider, "one").await?.json()?;
    let invites = format!(
        "/api/workspaces/{}/invites",
        own["id"].as_str().unwrap_or_default()
    );
    let new = json!({ "role": "member", "label": "me", "lifetime": "week" });
    let invite = send(&app, &world.outsider, Method::POST, &invites, new).await?;
    let invite: Value = invite.json()?;
    let url = invite["link"]["url"].as_str().unwrap_or_default();
    let (_, token) = url.split_once('#').unwrap_or_default();
    let with = json!({ "email": "nobody@example.org", "display_name": "Ana again", "password": "correct horse" });
    let body = json!({ "token": token, "account": { "kind": "new", "with": with } });
    let accept = app.call(Method::POST, "/api/auth/invites/accept");
    let joined = accept.json(body.to_string()).send().await?;
    assert_eq!(joined.status, StatusCode::OK);
    let cookie = joined.headers[header::SET_COOKIE].to_str()?;
    let (cookie, _) = cookie.split_once(';').unwrap_or_default();
    let call = app.call(Method::POST, "/api/workspaces");
    let refused = call
        .header(header::COOKIE, cookie)
        .json(named("five").to_string());
    let refused = refused.send().await?.refused_as()?;
    assert_eq!(refused, (403, ApiErrorCode::WorkspacesNotLetIn));
    db.close().await
}

#[tokio::test]
async fn an_admin_of_the_server_sees_every_workspace_and_ends_one_they_are_not_in() -> Result<()> {
    let (db, world, app) = world().await?;
    let (root, ana) = (&world.instance_admin, &world.outsider);
    let own: Value = make(&app, ana, "anas").await?.json()?;
    let id = own["id"].as_str().unwrap_or_default().to_owned();
    db.run(
        "INSERT INTO blobs (workspace_id, id, store_id, state, size_bytes, sha256, media_type, charged_bytes)
         VALUES ($1::uuid, uuidv7(), 1, 'ready', 1500000, sha256('x'), 'text/plain', storage_charge(1500000))",
        &[&id],
    )
    .await?;
    let list = async || {
        let answer = send(
            &app,
            root,
            Method::GET,
            "/api/admin/workspaces",
            Value::Null,
        );
        anyhow::Ok(answer.await?.json::<AdminWorkspaceList>()?.items)
    };
    let all = list().await?;
    let slugs: Vec<_> = all.iter().map(|one| one.slug.as_str()).collect();
    assert_eq!(slugs, ["anas", "a", "b"]);
    assert_eq!((all[0].members, all[0].files_mib), (1, 2));
    assert_eq!(all[0].made_by.as_ref().map(|it| it.user_id), Some(ana.id));
    assert_eq!((all[1].members, &all[1].made_by), (5, &None));

    let path = format!("/api/admin/workspaces/{id}");
    let end = async |who: &Actor, confirm: &str| {
        send(
            &app,
            who,
            Method::DELETE,
            &format!("{path}?confirm={confirm}"),
            Value::Null,
        )
        .await
    };
    // Not even its owner, who has another way.
    assert_eq!(end(ana, "anas").await?.refused_as()?.0, 403);
    assert_eq!(
        end(root, "a").await?.refused_as()?,
        (400, ApiErrorCode::BadRequest)
    );
    assert_eq!(list().await?.len(), 3);
    assert_eq!(end(root, "anas").await?.status, StatusCode::NO_CONTENT);
    assert_eq!(list().await?.len(), 2);
    assert_eq!(
        end(root, "anas").await?.refused_as()?,
        (404, ApiErrorCode::NotFound)
    );
    let within = format!("/api/workspaces/{id}");
    let inside = send(&app, ana, Method::GET, &within, Value::Null);
    assert_eq!(inside.await?.refused_as()?, (404, ApiErrorCode::NotFound));
    let log = "SELECT detail FROM instance_audit_log WHERE action = 'workspace_deleted' AND actor_id = $1::uuid";
    let log = db.texts(log, &[&root.id.0.to_string()]).await?;
    assert_eq!(log, [Some("Work (0 pages, 1 member)".to_owned())]);

    // What was public of a workspace is not any more once it is deleted, not only when its rows are cleaned up.
    let pages = PageWorld::create(&db, &world.b).await?;
    PublicWorld::create(&db, &world.b, &pages).await?;
    let b = world.b.id.0.to_string();
    let links = async || {
        let left = "SELECT count(*)::text FROM public_links WHERE workspace_id = $1::uuid";
        db.texts(left, &[&b]).await
    };
    assert_ne!(links().await?, [Some("0".to_owned())]);
    let path = format!("/api/admin/workspaces/{b}?confirm=b");
    let ended = send(&app, root, Method::DELETE, &path, Value::Null).await?;
    assert_eq!(ended.status, StatusCode::NO_CONTENT);
    assert_eq!(links().await?, [Some("0".to_owned())]);
    db.close().await
}
