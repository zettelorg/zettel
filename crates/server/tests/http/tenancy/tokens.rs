//! API tokens, from the outside.

use anyhow::Result;
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use zettel_api::{
    ApiErrorCode, ApiToken, AuditAction, AuditPage, AuditVia, CreatedApiToken, CurrentToken,
    TokenScope, WorkspaceRole,
};
use zettel_test_support::fixtures::PageWorld;

use super::{send, send_with_token, uri, world};
use crate::support::App;

#[tokio::test]
async fn the_secret_is_shown_once_and_does_what_its_scope_says() -> Result<()> {
    let (db, world, app) = world().await?;
    let (a, admin) = (&world.a, &world.a.admin);
    let tokens = uri(a, "/tokens");
    let everywhere = json!({ "kind": "workspace", "mcp": "refused" });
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
    let everywhere = json!({ "kind": "workspace", "mcp": "refused" });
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
    let new = json!({ "name": "All", "scope": "read", "lifetime": "week",
                      "reach": { "kind": "workspace", "mcp": "allowed" } });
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

/// What an AI client reads may tell it what to write. So it only reads, unless whoever made the token
/// agreed to more, or the token is for one space.
#[tokio::test]
async fn an_ai_client_writes_only_with_consent_or_inside_a_space() -> Result<()> {
    let (db, world, app) = world().await?;
    let (a, owner) = (&world.a, &world.a.owner);
    let team = PageWorld::create(&db, a).await?.team.id;
    let ai = App::for_ai_clients(&db);
    let silent = a.api_token(&db, owner, TokenScope::Admin).await?;
    let agreed = a.api_token(&db, owner, TokenScope::Admin).await?;
    let last_four = &agreed[agreed.len() - 4..];
    let agree = "UPDATE api_tokens SET mcp_writes_everywhere = TRUE WHERE last_four = $1";
    assert_eq!(db.run(agree, &[last_four]).await?, 1);

    let groups = uri(a, "/groups");
    let group = |name: &str| json!({ "name": name });
    let refused = send_with_token(&ai, &silent, Method::POST, &groups, group("One")).await?;
    assert_eq!(refused.refused_as()?, (403, ApiErrorCode::Forbidden));
    let seen = send_with_token(&ai, &silent, Method::GET, &groups, Value::Null).await?;
    assert_eq!(seen.status, StatusCode::OK, "it reads");
    let by_rest = send_with_token(&app, &silent, Method::POST, &groups, group("Two")).await?;
    assert_eq!(by_rest.status, StatusCode::CREATED, "the same token");
    let with_consent = send_with_token(&ai, &agreed, Method::POST, &groups, group("Three")).await?;
    assert_eq!(with_consent.status, StatusCode::CREATED);

    // With `write`, on a route of pages. Whether it is written yet does not matter here.
    let pages = uri(a, "/pages");
    let page = json!({ "parent": { "in": "space", "space_id": team }, "order": { "to": "last" },
                       "title": "New", "icon": null });
    let everywhere = a.api_token(&db, owner, TokenScope::Write).await?;
    let confined = a.space_token(&db, owner, TokenScope::Write, team).await?;
    for (from, token, gets_in) in [
        (&ai, &everywhere, false),
        (&app, &everywhere, true),
        (&ai, &confined, true),
    ] {
        let answer = send_with_token(from, token, Method::POST, &pages, page.clone()).await?;
        let is_refused = answer.status == StatusCode::FORBIDDEN;
        assert_eq!(is_refused, !gets_in, "{answer:?}");
    }
    db.close().await
}

/// Each token has 60 changes, and gets one back every 10 seconds. A slow machine may see a few more go
/// through.
#[tokio::test]
async fn an_ai_client_changes_only_so_much_and_reads_on() -> Result<()> {
    let (db, world, rest) = world().await?;
    let (a, admin) = (&world.a, &world.a.admin);
    let allowed = json!({ "kind": "workspace", "mcp": "allowed" });
    let new =
        json!({ "name": "Assistant", "scope": "admin", "reach": allowed, "lifetime": "week" });
    let made = send(&rest, admin, Method::POST, &uri(a, "/tokens"), new).await?;
    let made: CreatedApiToken = made.json()?;
    let secret = made.secret.expose();
    let groups = uri(a, "/groups");
    let name = |n: u32| json!({ "name": format!("Group {n}") });

    let app = App::for_ai_clients(&db);
    let mut changed = 0;
    let refused = loop {
        let answer = send_with_token(&app, secret, Method::POST, &groups, name(changed)).await?;
        if answer.status != StatusCode::CREATED {
            break answer;
        }
        changed += 1;
        anyhow::ensure!(changed < 120, "nothing stops it");
    };
    assert_eq!(refused.refused_as()?, (429, ApiErrorCode::RateLimited));
    assert!(refused.headers.contains_key("retry-after"), "{refused:?}");
    assert!(changed >= 60, "{changed}");

    let read = send_with_token(&app, secret, Method::GET, &groups, Value::Null).await?;
    assert_eq!(read.status, StatusCode::OK);
    let person = send(&app, admin, Method::POST, &groups, name(200)).await?;
    assert_eq!(person.status, StatusCode::CREATED);
    for n in 201..270 {
        let program = send_with_token(&rest, secret, Method::POST, &groups, name(n)).await?;
        assert_eq!(program.status, StatusCode::CREATED, "over REST");
    }
    db.close().await
}

#[tokio::test]
async fn a_program_can_ask_what_its_token_is() -> Result<()> {
    let (db, world, app) = world().await?;
    let (a, member) = (&world.a, &world.a.member);
    let reach = json!({ "kind": "workspace", "mcp": "refused" });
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
    let allowed = json!({ "kind": "workspace", "mcp": "allowed" });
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
    let created = log.entries.into_iter();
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
