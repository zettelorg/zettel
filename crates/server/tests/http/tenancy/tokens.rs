//! API tokens, from the outside.

use anyhow::Result;
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use zettel_api::{
    ApiErrorCode, ApiTokenList, AuditAction, AuditPage, AuditVia, CreatedApiToken, CurrentToken,
    GroupId, SpaceId, TokenScope, WorkspaceRole,
};
use zettel_test_support::fixtures::PageWorld;

use super::{send, send_with_token, uri, world};
use crate::support::App;

#[tokio::test]
async fn the_secret_is_shown_once_and_does_what_its_scope_says() -> Result<()> {
    let (db, world, app) = world().await?;
    let (a, admin) = (&world.a, &world.a.admin);
    let tokens = uri(a, "/tokens");
    let everywhere = json!({ "kind": "workspace" });
    let new = |scope: &str| json!({ "name": scope, "scope": scope, "reach": everywhere, "lifetime": "month" });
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
        list.json::<ApiTokenList>()?.items,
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
    let everywhere = json!({ "kind": "workspace" });
    let new = json!({ "name": "All", "scope": "admin", "reach": everywhere, "lifetime": "week" });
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

#[tokio::test]
async fn a_scope_that_does_not_fit_the_reach_names_the_field() -> Result<()> {
    let (db, world, app) = world().await?;
    let tokens = uri(&world.a, "/tokens");
    let new = json!({ "name": "All", "scope": "full", "lifetime": "week",
                      "reach": { "kind": "space", "space_id": SpaceId::generate() } });
    let refused = send(&app, &world.a.member, Method::POST, &tokens, new).await?;
    assert_eq!(refused.refused_as()?, (400, ApiErrorCode::BadRequest));
    assert_eq!(refused.error()?.field.as_deref(), Some("reach"));
    let new = json!({ "name": "All", "scope": "read", "lifetime": "week" });
    let unsaid = send(&app, &world.a.member, Method::POST, &tokens, new).await?;
    assert_eq!(unsaid.refused_as()?, (400, ApiErrorCode::BadRequest));
    assert!(unsaid.error()?.message.contains("reach"), "{unsaid:?}");
    db.close().await
}

/// Nothing in a request says that it came from an AI client, or that it did not.
#[tokio::test]
async fn no_header_and_no_cookie_changes_the_way_a_request_came() -> Result<()> {
    let (db, world, app) = world().await?;
    let secret = world
        .a
        .api_token(&db, &world.a.owner, TokenScope::Admin)
        .await?;
    let groups = uri(&world.a, "/groups");
    for (n, name) in [
        "channel",
        "x-channel",
        "mcp-session-id",
        "cookie",
        "x-zettel-channel",
    ]
    .into_iter()
    .enumerate()
    {
        let call = app.call(Method::POST, &groups);
        let call = call.header(header::AUTHORIZATION, format!("Bearer {secret}"));
        let call = call.header(name.parse()?, "channel=mcp");
        let body = json!({ "name": format!("Group {n}") }).to_string();
        let made = call.json(body).send().await?;
        assert_eq!(made.status, StatusCode::CREATED, "{name}");
    }
    db.close().await
}

/// What a token may do is its scope, for an AI client as for any other program.
#[tokio::test]
async fn an_ai_client_writes_as_far_as_the_scope_goes() -> Result<()> {
    let (db, world, app) = world().await?;
    let (a, owner) = (&world.a, &world.a.owner);
    let team = PageWorld::create(&db, a).await?.team.id;
    let ai = App::for_ai_clients(&db);
    let groups = uri(a, "/groups");
    let page = json!({ "space_id": team, "title": "New" });
    let pages = uri(a, "/pages");
    let confined = a.space_token(&db, owner, TokenScope::Write, team).await?;
    for (token, makes_a_group, makes_a_page) in [
        (a.api_token(&db, owner, TokenScope::Read).await?, 403, 403),
        (a.api_token(&db, owner, TokenScope::Write).await?, 403, 201),
        (confined, 403, 201),
        (a.api_token(&db, owner, TokenScope::Admin).await?, 201, 201),
    ] {
        for from in [&app, &ai] {
            let group = json!({ "name": format!("Group {}", GroupId::generate().0) });
            let group = send_with_token(from, &token, Method::POST, &groups, group).await?;
            assert_eq!(group.status, makes_a_group, "{group:?}");
            let made = send_with_token(from, &token, Method::POST, &pages, page.clone()).await?;
            assert_eq!(made.status, makes_a_page, "{made:?}");
        }
    }
    db.close().await
}

/// An older program says beside the whole workspace what AI clients may do there. An answer has the word that such a program
/// cannot read one without. Whoever asks that AI clients only read gets a token that only reads, or none.
#[tokio::test]
async fn what_an_older_program_says_about_ai_clients_is_kept_or_refused() -> Result<()> {
    let (db, world, app) = world().await?;
    let tokens = uri(&world.a, "/tokens");
    for reach in [
        json!({ "kind": "workspace" }),
        json!({ "kind": "workspace", "mcp": "refused" }),
        json!({ "kind": "workspace", "mcp": "allowed" }),
    ] {
        let new = json!({ "name": "Old", "scope": "read", "reach": reach, "lifetime": "week" });
        let made = send(&app, &world.a.member, Method::POST, &tokens, new).await?;
        assert_eq!(made.status, StatusCode::CREATED, "{reach}");
        let made = made.json::<Value>()?;
        let everywhere = json!({ "kind": "workspace", "mcp": "allowed" });
        assert_eq!(made["token"]["reach"], everywhere, "{reach}");
    }
    let reach = json!({ "kind": "workspace", "mcp": "refused" });
    for scope in ["write", "full"] {
        let new = json!({ "name": "Old", "scope": scope, "reach": reach, "lifetime": "week" });
        let answer = send(&app, &world.a.member, Method::POST, &tokens, new).await?;
        assert_eq!(answer.refused_as()?, (400, ApiErrorCode::BadRequest));
        let refused: zettel_api::ApiErrorBody = serde_json::from_slice(&answer.body)?;
        assert_eq!(refused.field.as_deref(), Some("reach"));
        assert!(refused.message.contains("scope `read`"), "{refused:?}");
    }
    db.close().await
}

/// Somebody who names a space means that space, whatever else they say. Without this they would get a token for
/// everything.
#[tokio::test]
async fn a_space_beside_the_whole_workspace_is_refused() -> Result<()> {
    let (db, world, app) = world().await?;
    let a = &world.a;
    let tokens = uri(a, "/tokens");
    let space = SpaceId::generate();
    let listed = async || -> Result<ApiTokenList> {
        let all = send(&app, &a.member, Method::GET, &tokens, Value::Null).await?;
        all.json()
    };
    let before = listed().await?;
    for (reach, field) in [
        (
            json!({ "kind": "workspace", "space_id": space }),
            "reach.space_id",
        ),
        (
            json!({ "space_id": space, "kind": "workspace", "mcp": "allowed" }),
            "reach.space_id",
        ),
        (
            json!({ "kind": "space", "space_id": space, "mcp": "allowed" }),
            "reach.mcp",
        ),
    ] {
        let new = json!({ "name": "x", "scope": "read", "reach": reach, "lifetime": "week" });
        let answer = send(&app, &a.member, Method::POST, &tokens, new).await?;
        assert_eq!(answer.refused_as()?, (400, ApiErrorCode::BadRequest));
        let refused: zettel_api::ApiErrorBody = serde_json::from_slice(&answer.body)?;
        assert_eq!(refused.field.as_deref(), Some(field), "{reach}");
    }
    assert_eq!(listed().await?, before, "a token was made");
    db.close().await
}

#[tokio::test]
async fn a_program_can_ask_what_its_token_is() -> Result<()> {
    let (db, world, app) = world().await?;
    let (a, member) = (&world.a, &world.a.member);
    let reach = json!({ "kind": "workspace" });
    let new = json!({ "name": "Backup", "scope": "write", "reach": reach, "lifetime": "week" });
    let made = send(&app, member, Method::POST, &uri(a, "/tokens"), new).await?;
    let made: CreatedApiToken = made.json()?;
    let secret = made.secret.expose();
    let own = send_with_token(&app, secret, Method::GET, "/api/token", Value::Null).await?;
    assert!(!String::from_utf8_lossy(&own.body).contains(secret));
    let own: CurrentToken = own.json()?;
    assert_eq!(
        (own.token.id, own.token.name),
        (made.token.id, made.token.name)
    );
    assert_eq!(
        (own.token.scope, own.token.reach),
        (made.token.scope, made.token.reach)
    );
    assert_eq!(
        (own.workspace.id, own.workspace.role),
        (a.id, WorkspaceRole::Member)
    );
    assert_eq!(own.user.user_id, member.id);

    let person = send(&app, member, Method::GET, "/api/token", Value::Null).await?;
    assert_eq!(person.refused_as()?, (403, ApiErrorCode::Forbidden));
    let path = uri(a, &format!("/tokens/{}", made.token.id.0));
    send(&app, member, Method::DELETE, &path, Value::Null).await?;
    let ended = send_with_token(&app, secret, Method::GET, "/api/token", Value::Null).await?;
    assert_eq!(ended.refused_as()?, (401, ApiErrorCode::Unauthenticated));
    db.close().await
}

/// Admins see that a program did it, and which one, also when its token is gone.
#[tokio::test]
async fn the_log_says_through_what_something_was_done() -> Result<()> {
    let (db, world, rest) = world().await?;
    let (a, admin) = (&world.a, &world.a.admin);
    let ai = App::for_ai_clients(&db);
    let allowed = json!({ "kind": "workspace" });
    let new =
        json!({ "name": "Assistant", "scope": "admin", "reach": allowed, "lifetime": "week" });
    let made = send(&rest, admin, Method::POST, &uri(a, "/tokens"), new).await?;
    let made: CreatedApiToken = made.json()?;
    let secret = made.secret.expose();
    let groups = uri(a, "/groups");
    let name = |name: &str| json!({ "name": name });
    send(&rest, admin, Method::POST, &groups, name("by hand")).await?;
    send_with_token(&rest, secret, Method::POST, &groups, name("by a script")).await?;
    send_with_token(&ai, secret, Method::POST, &groups, name("by an AI")).await?;
    let path = uri(a, &format!("/tokens/{}", made.token.id.0));
    send(&rest, admin, Method::DELETE, &path, Value::Null).await?;

    let log = send(&rest, admin, Method::GET, &uri(a, "/audit"), Value::Null).await?;
    let log: AuditPage = log.json()?;
    let created = log.items.into_iter();
    let created = created.filter(|entry| entry.action == AuditAction::GroupCreated);
    let created: Vec<_> = created
        .map(|entry| (entry.detail.unwrap_or_default(), entry.via))
        .collect();
    let token = made.token.name;
    let expected = [
        (
            "by an AI".to_owned(),
            AuditVia::Mcp {
                token: token.clone(),
            },
        ),
        ("by a script".to_owned(), AuditVia::Rest { token }),
        ("by hand".to_owned(), AuditVia::Session),
    ];
    assert_eq!(created, expected);
    db.close().await
}
