//! `/api/admin`: accounts, reset links and the log.

use anyhow::{Context as _, Result};
use axum::http::{Method, StatusCode, header};
use serde_json::json;
use zettel_api::{
    AccountRole, AccountStatus, AdminUser, AdminUserList, ApiErrorCode, AuditAction, AuditPage,
    CopyableLink, PasswordResetDone, ResetAccount,
};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, PASSWORD, World};

use super::{is_still_signed_in, sign_in};
use crate::support::{Answer, App};

async fn change(app: &App, by: &Actor, who: &Actor, what: &str) -> Result<Answer> {
    let uri = format!("/api/admin/users/{}", who.id.0);
    let call = app.call(Method::PATCH, &uri).cookie(by);
    call.json(json!({ "change": what }).to_string())
        .send()
        .await
}

async fn make_link(app: &App, by: &Actor, who: &Actor) -> Result<Answer> {
    let uri = format!("/api/admin/users/{}/reset-link", who.id.0);
    app.call(Method::POST, &uri).cookie(by).send().await
}

async fn reset(app: &App, token: &str, password: &str) -> Result<Answer> {
    let body = json!({ "token": token, "password": password });
    let call = app.call(Method::POST, "/api/auth/password-reset");
    call.json(body.to_string()).send().await
}

/// The token in a link, and where the link leads.
fn token_of(link: &CopyableLink) -> Result<&str> {
    let token = link
        .url
        .expose()
        .strip_prefix("http://localhost:8080/reset#");
    token.context("not a reset link")
}

#[tokio::test]
async fn accounts_are_listed_by_name_with_what_is_known_about_them() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let app = App::new(&db);
    let rename = "UPDATE users SET display_name = 'aaron' WHERE id = $1::uuid";
    db.run(rename, &[&world.outsider.id.0.to_string()]).await?;
    let signed_out = "DELETE FROM sessions WHERE user_id = $1::uuid";
    db.run(signed_out, &[&world.both.id.0.to_string()]).await?;
    let disabled = change(&app, &world.instance_admin, &world.a.member, "disable").await?;
    let disabled: AdminUser = disabled.json()?;

    let call = app.call(Method::GET, "/api/admin/users");
    let users = call
        .cookie(&world.instance_admin)
        .send()
        .await?
        .json::<AdminUserList>()?
        .items;
    let names: Vec<_> = users
        .iter()
        .map(|user| user.display_name.as_str())
        .collect();
    let mut sorted = names.clone();
    sorted.sort_by_key(|name| name.to_lowercase());
    assert_eq!(names, sorted);
    assert_eq!((names.len(), names[0]), (11, "aaron"));
    let find = |actor: &Actor| users.iter().find(|user| user.id == actor.id);
    let root = find(&world.instance_admin).context("root")?;
    assert_eq!(root.instance_role, AccountRole::Admin);
    assert_eq!(root.account, AccountStatus::Enabled);
    assert!(root.last_seen_at.is_some());
    assert_eq!(find(&world.both).context("both")?.last_seen_at, None);
    assert_eq!(find(&world.a.member), Some(&disabled));
    assert!(matches!(disabled.account, AccountStatus::Disabled { .. }));
    db.close().await
}

#[tokio::test]
async fn an_admin_disables_and_enables_an_account_but_not_their_own() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let app = App::new(&db);
    let (root, ana) = (&world.instance_admin, &world.a.member);
    let own = change(&app, root, root, "disable").await?;
    assert_eq!(own.refused_as()?, (409, ApiErrorCode::Conflict));
    let last = change(&app, root, root, "remove_admin").await?;
    assert_eq!(last.refused_as()?, (409, ApiErrorCode::LastAdmin));

    assert_eq!(change(&app, root, ana, "disable").await?.status, 200);
    assert!(!is_still_signed_in(&app, ana).await?);
    assert_eq!(sign_in(&app, &ana.email, PASSWORD).await?.status, 401);
    assert_eq!(change(&app, root, ana, "enable").await?.status, 200);
    assert_eq!(sign_in(&app, &ana.email, PASSWORD).await?.status, 200);

    assert_eq!(change(&app, root, ana, "make_admin").await?.status, 200);
    let ben = change(&app, ana, &world.a.guest, "make_admin").await?;
    assert_eq!(ben.refused_as()?, (401, ApiErrorCode::Unauthenticated));
    let outsider = change(&app, &world.outsider, ana, "disable").await?;
    assert_eq!(outsider.refused_as()?, (403, ApiErrorCode::Forbidden));
    db.close().await
}

#[tokio::test]
async fn a_reset_link_gives_an_account_back_to_its_owner_once() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let app = App::new(&db);
    let (root, ana) = (&world.instance_admin, &world.a.member);
    let old: CopyableLink = make_link(&app, root, ana).await?.json()?;
    let answer = make_link(&app, root, ana).await?;
    assert_eq!(answer.status, StatusCode::CREATED);
    let link: CopyableLink = answer.json()?;

    let mut bodies = Vec::new();
    let replaced = reset(&app, token_of(&old)?, "battery staple").await?;
    bodies.push(replaced);
    let done = reset(&app, token_of(&link)?, "battery staple").await?;
    assert_eq!(done.status, StatusCode::OK);
    assert_eq!(&done.body[..], br#"{"account":"enabled"}"#);
    assert!(!is_still_signed_in(&app, ana).await?);
    assert_eq!(sign_in(&app, &ana.email, PASSWORD).await?.status, 401);
    let signed_in = sign_in(&app, &ana.email, "battery staple").await?;
    assert_eq!(signed_in.status, StatusCode::OK);

    bodies.push(reset(&app, token_of(&link)?, "another staple").await?);
    let expire = "UPDATE password_resets SET expires_at = now()";
    db.run(expire, &[]).await?;
    bodies.push(reset(&app, &world.reset_token, "another staple").await?);
    bodies.push(reset(&app, &"ab".repeat(32), "another staple").await?);
    for answer in &bodies {
        assert_eq!(answer.refused_as()?, (410, ApiErrorCode::LinkInvalid));
        assert_eq!(answer.body, bodies[0].body);
    }

    db.close().await
}

/// The way to give a hacked account back: at no time does the old password work.
#[tokio::test]
async fn a_disabled_account_gets_its_new_password_before_it_is_enabled() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let app = App::new(&db);
    let (root, ana) = (&world.instance_admin, &world.a.member);
    assert_eq!(change(&app, root, ana, "disable").await?.status, 200);
    let link: CopyableLink = make_link(&app, root, ana).await?.json()?;
    let done = reset(&app, token_of(&link)?, "battery staple").await?;
    let answer: PasswordResetDone = done.json()?;
    assert_eq!(answer.account, ResetAccount::Disabled);
    assert!(!done.headers.contains_key(header::SET_COOKIE));

    let new = sign_in(&app, &ana.email, "battery staple").await?;
    assert_eq!(new.refused_as()?, (401, ApiErrorCode::InvalidCredentials));
    assert_eq!(change(&app, root, ana, "enable").await?.status, 200);
    assert_eq!(sign_in(&app, &ana.email, PASSWORD).await?.status, 401);
    let new = sign_in(&app, &ana.email, "battery staple").await?;
    assert_eq!(new.status, StatusCode::OK);
    db.close().await
}

#[tokio::test]
async fn only_a_link_that_works_costs_a_password_hash() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let app = App::that_cannot_hash(&db);
    let made_up = reset(&app, &"ab".repeat(32), "battery staple").await?;
    assert_eq!(made_up.refused_as()?, (410, ApiErrorCode::LinkInvalid));
    let real = reset(&app, &world.reset_token, "battery staple").await?;
    assert_eq!(real.refused_as()?, (429, ApiErrorCode::RateLimited));
    assert!(is_still_signed_in(&app, &world.outsider).await?);
    db.close().await
}

#[tokio::test]
async fn the_log_is_read_page_by_page_from_the_latest_line() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let app = App::new(&db);
    let root = &world.instance_admin;
    // All at the same time, so only the id tells their order.
    let lines = "INSERT INTO instance_audit_log (id, actor_id, action, subject_id, detail, at)
                 SELECT ('00000000-0000-7000-8000-' || lpad(n::text, 12, '0'))::uuid, $1::uuid,
                        'workspace_created', $1::uuid, 'n' || n, '2026-01-01'
                   FROM generate_series(1, 250) AS n";
    db.run(lines, &[&root.id.0.to_string()]).await?;
    assert_eq!(
        change(&app, root, &world.outsider, "disable").await?.status,
        200
    );

    let mut uri = "/api/admin/audit".to_owned();
    let mut pages = Vec::new();
    loop {
        let answer = app.call(Method::GET, &uri).cookie(root).send().await?;
        let page: AuditPage = answer.json()?;
        let next = page.next;
        pages.push(page.items);
        let Some(next) = next else { break };
        uri = format!("/api/admin/audit?after={}", next.0);
    }
    let sizes: Vec<_> = pages.iter().map(Vec::len).collect();
    assert_eq!(sizes, [100, 100, 51]);
    let latest = &pages[0][0];
    assert_eq!(latest.action, AuditAction::UserDisabled);
    assert_eq!(latest.subject, Some(world.outsider.id.0.to_string()));
    let actor = latest.actor.as_ref().context("an actor")?;
    assert_eq!(
        (actor.user_id, actor.display_name.as_str()),
        (root.id, "Root")
    );
    let details: Vec<_> = pages
        .iter()
        .flatten()
        .skip(1)
        .map(|line| line.detail.clone())
        .collect();
    let expected: Vec<_> = (1..=250).rev().map(|n| Some(format!("n{n}"))).collect();
    assert_eq!(details, expected);
    db.close().await
}
