//! Invites, for the admins who make them and for whoever has the link.

use anyhow::{Context as _, Result};
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use zettel_api::{
    ApiErrorCode, CopyableLink, CreatedInvite, InviteList, InvitePreview, InviteStatus,
    InviteViewer, PasswordSignIn, TokenScope, WorkspaceRole, WorkspaceSummary,
};
use zettel_server::Config;
use zettel_test_support::fixtures::Actor;

use super::{send, uri, world};
use crate::support::{Answer, App};

const PREVIEW: &str = "/api/auth/invites/preview";
const ACCEPT: &str = "/api/auth/invites/accept";

/// The secret in a link, which is after the `#` so that no server ever logs it.
fn secret(link: &CopyableLink) -> Result<&str> {
    link.url
        .expose()
        .strip_prefix("http://localhost:8080/invite#")
        .with_context(|| format!("not a link to an invite: {:?}", link.url))
}

fn as_new(token: &str, email: &str) -> Value {
    let with = json!({ "email": email, "display_name": "Ana", "password": "correct horse" });
    json!({ "token": token, "account": { "kind": "new", "with": with } })
}

fn as_current(token: &str) -> Value {
    json!({ "token": token, "account": { "kind": "current" } })
}

/// A request by somebody who may or may not be signed in.
async fn post(app: &App, uri: &str, actor: Option<&Actor>, body: Value) -> Result<Answer> {
    let call = app.call(Method::POST, uri).json(body.to_string());
    match actor {
        Some(actor) => call.cookie(actor).send().await,
        None => call.send().await,
    }
}

#[tokio::test]
async fn a_link_is_shown_when_it_is_made_and_never_again() -> Result<()> {
    let (db, world, app) = world().await?;
    let (invites, admin) = (uri(&world.a, "/invites"), &world.a.admin);
    let new = json!({ "role": "admin", "label": "Bob", "lifetime": "week" });
    let made = send(&app, admin, Method::POST, &invites, new).await?;
    assert_eq!(made.status, StatusCode::CREATED);
    let made: CreatedInvite = made.json()?;
    assert_eq!(made.link.expires_at, made.invite.expires_at);
    let old = secret(&made.link)?.to_owned();
    let one = format!("{invites}/{}", made.invite.id.0);

    let renewed = send(
        &app,
        admin,
        Method::POST,
        &format!("{one}/link"),
        Value::Null,
    )
    .await?;
    let renewed: CopyableLink = renewed.json()?;
    assert_eq!(renewed.expires_at, made.invite.expires_at);
    let new = secret(&renewed)?.to_owned();
    assert_ne!(old, new);
    let token = |token: &str| json!({ "token": token });
    let gone = post(&app, PREVIEW, None, token(&old)).await?;
    assert_eq!(gone.refused_as()?, (410, ApiErrorCode::LinkInvalid));

    let list = send(&app, admin, Method::GET, &invites, Value::Null).await?;
    let shown = post(&app, PREVIEW, None, token(&new)).await?;
    for answer in [&list, &shown] {
        let text = String::from_utf8(answer.body.to_vec())?;
        for hidden in [&old, &new, "url"] {
            assert!(!text.contains(hidden), "{text}");
        }
    }
    let list = list.json::<InviteList>()?.items;
    assert_eq!(list.first().map(|invite| invite.id), Some(made.invite.id));

    let revoked = send(&app, admin, Method::DELETE, &one, Value::Null).await?;
    assert_eq!(revoked.status, StatusCode::NO_CONTENT);
    let gone = post(&app, PREVIEW, None, token(&new)).await?;
    assert_eq!(gone.refused_as()?, (410, ApiErrorCode::LinkInvalid));
    db.close().await
}

#[tokio::test]
async fn a_new_account_joins_signed_in_and_the_admins_see_who_came() -> Result<()> {
    let (db, world, app) = world().await?;
    let token = &world.a.invite_token;
    let joined = post(&app, ACCEPT, None, as_new(token, "ana@example.org")).await?;
    let summary: WorkspaceSummary = joined.json()?;
    assert_eq!(
        (summary.id, summary.role),
        (world.a.id, WorkspaceRole::Member)
    );
    let cookie = joined
        .headers
        .get(header::SET_COOKIE)
        .context("no cookie")?;
    let cookie = cookie.to_str()?.split(';').next().context("empty")?;
    let me = app
        .call(Method::GET, "/api/session")
        .header(header::COOKIE, cookie);
    let me: Value = me.send().await?.json()?;
    assert_eq!(me["me"]["email"], "ana@example.org");
    assert_eq!(me["me"]["instance_role"], "user");

    let invites = uri(&world.a, "/invites");
    let list = send(&app, &world.a.admin, Method::GET, &invites, Value::Null).await?;
    let list = list.json::<InviteList>()?.items;
    let InviteStatus::Accepted { by: Some(by), .. } = &list[0].status else {
        anyhow::bail!("not accepted: {list:?}");
    };
    assert_eq!(by.display_name.as_str(), "Ana");
    // Too late to withdraw it, and it stays in the list.
    let one = format!("{invites}/{}", world.a.invite.0);
    let late = send(&app, &world.a.admin, Method::DELETE, &one, Value::Null).await?;
    assert_eq!(late.refused_as()?, (409, ApiErrorCode::Conflict));
    let still = send(&app, &world.a.admin, Method::GET, &invites, Value::Null).await?;
    assert_eq!(still.json::<InviteList>()?.items, list);
    db.close().await
}

#[tokio::test]
async fn whoever_is_signed_in_joins_without_a_new_session() -> Result<()> {
    let (db, world, app) = world().await?;
    let token = &world.a.invite_token;
    let shown = post(
        &app,
        PREVIEW,
        Some(&world.outsider),
        json!({ "token": token }),
    )
    .await?;
    let shown: InvitePreview = shown.json()?;
    assert!(
        matches!(shown.viewer, InviteViewer::SignedIn { .. }),
        "{shown:?}"
    );
    let joined = post(&app, ACCEPT, Some(&world.outsider), as_current(token)).await?;
    assert_eq!(joined.json::<WorkspaceSummary>()?.id, world.a.id);
    assert!(joined.headers.get(header::SET_COOKIE).is_none());
    db.close().await
}

/// None of these uses the invite up.
#[tokio::test]
async fn an_invite_stays_open_for_the_right_person() -> Result<()> {
    let (db, world, app) = world().await?;
    let token = &world.a.invite_token;
    let sign_in = (401, ApiErrorCode::Unauthenticated);
    let nobody = post(&app, ACCEPT, None, as_current(token)).await?;
    assert_eq!(nobody.refused_as()?, sign_in);
    // An API token next to the cookie of somebody who could: the header counts, and is no person.
    let secret = world
        .b
        .api_token(&db, &world.b.owner, TokenScope::Admin)
        .await?;
    let program = app
        .call(Method::POST, ACCEPT)
        .cookie(&world.outsider)
        .header(header::AUTHORIZATION, format!("Bearer {secret}"))
        .json(as_current(token).to_string());
    assert_eq!(program.send().await?.refused_as()?, sign_in);
    let member = post(&app, ACCEPT, Some(&world.a.guest), as_current(token)).await?;
    assert_eq!(member.refused_as()?, (409, ApiErrorCode::Conflict));
    let taken = post(&app, ACCEPT, None, as_new(token, &world.outsider.email)).await?;
    assert_eq!(taken.refused_as()?, (409, ApiErrorCode::EmailTaken));
    assert_eq!(taken.error()?.field.as_deref(), Some("account.with.email"));
    assert!(taken.headers.get(header::SET_COOKIE).is_none());

    let joined = post(&app, ACCEPT, None, as_new(token, "ana@example.org")).await?;
    assert_eq!(joined.status, StatusCode::OK);
    db.close().await
}

#[tokio::test]
async fn every_link_that_does_not_work_gets_the_same_answer() -> Result<()> {
    let (db, world, app) = world().await?;
    let token = &world.a.invite_token;
    let made_up = "ab".repeat(32);
    let mut bodies = Vec::new();
    for sql in [
        "UPDATE invites SET expires_at = now()",
        "UPDATE invites SET expires_at = now() + interval '1 day', accepted_at = now()",
        "UPDATE invites SET accepted_at = NULL, created_by = NULL",
        "DELETE FROM invites",
    ] {
        db.run(sql, &[]).await?;
        for token in [token, &made_up] {
            for (uri, body) in [
                (PREVIEW, json!({ "token": token })),
                (ACCEPT, as_new(token, "ana@example.org")),
                (ACCEPT, as_current(token)),
            ] {
                let answer = post(&app, uri, Some(&world.outsider), body).await?;
                assert_eq!(
                    answer.refused_as()?,
                    (410, ApiErrorCode::LinkInvalid),
                    "{sql}"
                );
                bodies.push(answer.body);
            }
        }
    }
    bodies.dedup();
    assert_eq!(bodies.len(), 1, "{bodies:?}");
    db.close().await
}

/// Whoever is there already, or comes through the provider, is not affected.
#[tokio::test]
async fn where_passwords_are_off_nobody_joins_with_one() -> Result<()> {
    let (db, world, _) = world().await?;
    let config = Config {
        password_sign_in: PasswordSignIn::Admins,
        ..Config::for_tests()
    };
    let app = App::with_config(&db, config);
    let token = &world.a.invite_token;
    for token in [token.as_str(), &"ab".repeat(32)] {
        let refused = post(&app, ACCEPT, None, as_new(token, "ana@example.org")).await?;
        assert_eq!(
            refused.refused_as()?,
            (403, ApiErrorCode::PasswordSignInOff)
        );
    }
    let joined = post(&app, ACCEPT, Some(&world.outsider), as_current(token)).await?;
    assert_eq!(joined.status, StatusCode::OK);
    db.close().await
}

#[tokio::test]
async fn a_made_up_link_costs_no_password_hash() -> Result<()> {
    let (db, world, _) = world().await?;
    let app = App::that_cannot_hash(&db);
    let made_up = post(
        &app,
        ACCEPT,
        None,
        as_new(&"ab".repeat(32), "ana@example.org"),
    );
    let made_up = made_up.await?;
    assert_eq!(made_up.refused_as()?, (410, ApiErrorCode::LinkInvalid));
    let good = as_new(&world.a.invite_token, "ana@example.org");
    let good = post(&app, ACCEPT, None, good).await?;
    assert_eq!(
        good.refused_as()?,
        (429, ApiErrorCode::RateLimited),
        "it did not hash"
    );
    db.close().await
}
