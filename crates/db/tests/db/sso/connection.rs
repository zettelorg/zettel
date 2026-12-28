//! The ways into one's own account, and taking one away.

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::{
    ApiErrorCode, Disconnect, InstanceRole, LinkState, PasswordSignIn, PasswordState, SsoFailure,
};
use zettel_db::sso::Admit;
use zettel_db::{AccountSignal, Committed};
use zettel_test_support::fixtures::{Actor, ISSUER};

use super::support::{Claims, GROUP, Server, why};
use crate::identity::still_waits;
use crate::support::{refused_as, run, session, session_hash};

const EVERYONE: PasswordSignIn = PasswordSignIn::Everyone;

#[tokio::test]
async fn the_only_way_in_stays() -> Result<()> {
    let server = Server::new().await?;
    let (db, pool) = (&server.db, server.test.pool());
    let mut n = 0;
    for by_hand in [InstanceRole::User, InstanceRole::Admin] {
        for group in [None, Some(GROUP)] {
            for has_password in [true, false] {
                for policy in [EVERYONE, PasswordSignIn::Admins] {
                    n += 1;
                    let case = format!("{by_hand:?} {group:?} {has_password} {policy:?}");
                    let actor = Actor::create(pool, &format!("p{n}"), by_hand).await?;
                    actor.connect(pool, ISSUER, group).await?;
                    if !has_password {
                        let forget = "UPDATE users SET password_hash = NULL WHERE id = $1";
                        run(pool, forget, &actor).await?;
                    }
                    let counts = policy == EVERYONE || by_hand == InstanceRole::Admin;
                    let allowed = has_password && counts;

                    let principal = server.principal(&actor).await?;
                    let (password, link) = db.account_sign_in(&principal, ISSUER, policy).await?;
                    assert_eq!(password == PasswordState::Set, has_password, "{case}");
                    let LinkState::Linked {
                        disconnect,
                        is_server_admin,
                        ..
                    } = link
                    else {
                        anyhow::bail!("{case}: not connected");
                    };
                    assert_eq!(disconnect == Disconnect::Allowed, allowed, "{case}");
                    assert_eq!(is_server_admin, group.is_some(), "{case}");
                    let done = db.disconnect_identity(&principal, ISSUER, policy).await;
                    let expected = (!allowed).then_some(ApiErrorCode::Conflict);
                    assert_eq!(refused_as(done), expected, "{case}");
                }
            }
        }
    }
    server.test.close().await
}

#[tokio::test]
async fn disconnecting_ends_the_other_sessions_and_the_role_of_the_group() -> Result<()> {
    let server = Server::new().await?;
    let (db, pool) = (&server.db, server.test.pool());
    let with_password = &server.ana;
    with_password.connect(pool, ISSUER, Some(GROUP)).await?;
    let this = with_password.elsewhere(pool).await?;
    let other = with_password.elsewhere(pool).await?;
    for actor in [&this, &other] {
        actor.began_at(pool, ISSUER).await?;
    }
    let fresh = "UPDATE sso_sessions SET auth_time = now()";
    server.test.run(fresh, &[]).await?;
    server.root.connect(pool, ISSUER, None).await?;
    server.root.began_at(pool, ISSUER).await?;

    let principal = server.principal(&this).await?;
    assert!(principal.instance_admin().is_some());
    let mut signals = db.signals();
    db.disconnect_identity(&principal, ISSUER, EVERYONE).await?;
    let ended = AccountSignal::SessionEnded(other.session);
    assert_eq!(*signals.try_recv()?, Committed::Account(vec![ended]));
    assert!(session(db, &other).await?.is_none());
    let kept = session(db, &this).await?.context("this session stays")?;
    assert!(kept.instance_admin().is_none());
    for actor in [with_password, &server.root] {
        assert!(session(db, actor).await?.is_some());
    }
    assert_eq!(server.log().await?, ["sso_disconnected Ana"]);

    let (_, link) = db.account_sign_in(&kept, ISSUER, EVERYONE).await?;
    assert_eq!(link, LinkState::NotLinked);
    let again = db.disconnect_identity(&kept, ISSUER, EVERYONE).await;
    assert_eq!(refused_as(again), Some(ApiErrorCode::NotFound));
    server.test.close().await
}

/// The person at the provider is a stranger again, and the address belongs to an account.
#[tokio::test]
async fn after_a_reset_the_old_connection_opens_nothing() -> Result<()> {
    let server = Server::new().await?;
    let pool = server.test.pool();
    server.ana.connect(pool, ISSUER, None).await?;
    let link = "INSERT INTO password_resets (token_sha256, user_id, expires_at)
                VALUES (sha256(convert_to($2, 'UTF8')), $1::uuid, now() + interval '1 day')";
    let (ana, token) = (server.ana.id.0.to_string(), "ab".repeat(32));
    server.test.run(link, &[&ana, &token]).await?;
    let token = zettel_api::ResetToken::try_from(token)?;
    let new = zettel_api::NewPassword::try_from("battery staple".to_owned())?;
    let new = zettel_db::PasswordHash::of(&new);
    let token = zettel_db::SecretHash::of(&token);
    server.db.reset_password(&token, &new, None).await?;
    let claims = server.claims()?;
    let refused = server.sign_in(&claims, Admit::Anyone, 1).await?;
    assert_eq!(why(refused), Some(SsoFailure::EmailTaken));
    server.test.close().await
}

#[tokio::test]
async fn disconnecting_needs_a_session_that_is_there_and_recent() -> Result<()> {
    for (end, expected) in [
        (
            "UPDATE sessions SET created_at = now() - interval '16 minutes' WHERE user_id = $1",
            ApiErrorCode::Reauthenticate,
        ),
        (
            "DELETE FROM sessions WHERE user_id = $1",
            ApiErrorCode::Unauthenticated,
        ),
        (
            "UPDATE users SET disabled_at = now() WHERE id = $1",
            ApiErrorCode::Unauthenticated,
        ),
    ] {
        let server = Server::new().await?;
        server.ana.connect(server.test.pool(), ISSUER, None).await?;
        let principal = server.principal(&server.ana).await?;
        run(server.test.pool(), end, &server.ana).await?;
        let refused = server.db.disconnect_identity(&principal, ISSUER, EVERYONE);
        assert_eq!(refused_as(refused.await), Some(expected), "{end}");
        assert_eq!(server.count("SELECT subject FROM identities").await?, 1);
        server.test.close().await?;
    }
    Ok(())
}

#[tokio::test]
async fn a_provider_with_a_new_address_keeps_its_people() -> Result<()> {
    const NEW: &str = "https://new.example.org/";
    let server = Server::new().await?;
    let (db, pool) = (&server.db, server.test.pool());
    server.ana.connect(pool, ISSUER, Some(GROUP)).await?;
    server.ana.began_at(pool, ISSUER).await?;
    server.root.connect(pool, ISSUER, None).await?;
    assert_eq!(db.move_issuer(ISSUER, ISSUER).await?, 0);
    assert_eq!(db.move_issuer(ISSUER, NEW).await?, 2);
    let ana = server.principal(&server.ana).await?;
    assert!(ana.instance_admin().is_some());
    let mut claims = server.claims()?;
    claims.issuer = NEW;
    assert_eq!(why(server.sign_in(&claims, Admit::Known, 1).await?), None);
    assert_eq!(db.move_issuer(ISSUER, NEW).await?, 0);

    // Somebody is connected under both.
    server.root.connect(pool, ISSUER, None).await?;
    let clash = db.move_issuer(ISSUER, NEW).await;
    assert_eq!(refused_as(clash), Some(ApiErrorCode::Conflict));
    // The same account with another person counts as well: it would have two connections.
    let other = "UPDATE identities SET subject = 'somebody else' WHERE issuer = $1";
    server.test.run(other, &[ISSUER]).await?;
    let clash = db.move_issuer(ISSUER, NEW).await;
    assert_eq!(refused_as(clash), Some(ApiErrorCode::Conflict));
    let left = "SELECT subject FROM identities WHERE issuer = 'https://new.example.org/'";
    assert_eq!(server.count(left).await?, 2);
    server.test.close().await
}

#[tokio::test]
async fn an_admin_sees_who_is_not_connected() -> Result<()> {
    let server = Server::new().await?;
    let pool = server.test.pool();
    let cy = Claims::of("Cy")?;
    server.sign_in(&cy, Admit::Anyone, 1).await?;
    let gone = Actor::create(pool, "Gone", InstanceRole::User).await?;
    run(
        pool,
        "UPDATE users SET disabled_at = now() WHERE id = $1",
        &gone,
    )
    .await?;
    let root = server.principal(&server.root).await?;
    let root = root.instance_admin().context("an admin")?;
    let unlinked = server.db.unlinked_accounts(&root, ISSUER).await?;
    let names: Vec<&str> = unlinked.iter().map(|it| it.display_name.as_str()).collect();
    assert_eq!(names, ["Ana"]);
    server.test.close().await
}

/// Signing out waits for a change that this session is in the middle of, and does not end it halfway.
#[tokio::test]
async fn a_session_does_not_end_while_it_changes_the_account() -> Result<()> {
    let server = Server::new().await?;
    let pool = server.test.pool();
    server.ana.connect(pool, ISSUER, None).await?;
    let ana = server.principal(&server.ana).await?;
    let mut stop = pool.begin().await?;
    sqlx::query("LOCK TABLE identities IN SHARE MODE")
        .execute(&mut *stop)
        .await?;
    let mut tasks = JoinSet::new();
    let db = server.db.clone();
    tasks.spawn(async move { db.disconnect_identity(&ana, ISSUER, EVERYONE).await });
    still_waits(&server.test, &mut tasks, 1).await?;
    let (db, secret) = (server.db.clone(), session_hash(&server.ana)?);
    tasks.spawn(async move { db.end_session(&secret).await });
    still_waits(&server.test, &mut tasks, 2).await?;
    stop.rollback().await?;
    while let Some(done) = tasks.join_next().await {
        done??;
    }
    assert_eq!(server.log().await?, ["sso_disconnected Ana"]);
    assert!(session(&server.db, &server.ana).await?.is_none());
    server.test.close().await
}
