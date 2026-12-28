//! Signing in and out.

use anyhow::{Context as _, Result};
use sqlx::PgPool;
use std::net::IpAddr;
use tokio::task::JoinSet;
use zettel_api::{
    ApiErrorCode, NewPassword, PasswordInput, PasswordSignIn, SessionId, SessionKind,
};
use zettel_db::{
    AccountSignal, ClientInfo, Committed, NewSession, PasswordHash, SecretHash, SessionSecret,
    VerifiedPassword,
};
use zettel_test_support::Stored;
use zettel_test_support::fixtures::{Actor, PASSWORD};

use super::still_waits;
use crate::support::{refused_as, run, session, session_hash, world};

const EVERYONE: PasswordSignIn = PasswordSignIn::Everyone;

/// The proof that `actor` typed their password.
pub(crate) async fn verified(pool: &PgPool, actor: &Actor) -> Result<VerifiedPassword> {
    let stored: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
        .bind(actor.id.0)
        .fetch_one(pool)
        .await?;
    let typed = PasswordInput::try_from(PASSWORD.to_owned())?;
    let verified = PasswordHash::try_from(stored)?.verify(&typed);
    verified.context("wrong password")
}

pub(crate) fn new_secret() -> SessionSecret {
    SessionSecret::from_bytes(&[7; 32])
}

pub(crate) fn new_session(token: &SecretHash<SessionSecret>) -> NewSession<'_> {
    NewSession {
        token,
        ip: Some(IpAddr::from([192, 0, 2, 1])),
        user_agent: None,
        kind: SessionKind::Browser,
    }
}

async fn sessions_of(pool: &PgPool, actor: &Actor) -> Result<Vec<SessionId>> {
    let ids = sqlx::query_scalar("SELECT id FROM sessions WHERE user_id = $1 ORDER BY id")
        .bind(actor.id.0)
        .fetch_all(pool)
        .await?;
    Ok(ids.into_iter().map(SessionId).collect())
}

#[tokio::test]
async fn signing_in_makes_a_session_and_lists_the_workspaces() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let password = verified(test_db.pool(), &world.both).await?;
    let secret = SecretHash::of(&new_secret());
    let long = "é".repeat(500);
    let session = NewSession {
        user_agent: Some(&long),
        ..new_session(&secret)
    };
    let me = db
        .start_session(world.both.id, &password, session, EVERYONE, None)
        .await?;
    assert_eq!(me.user_id, world.both.id);
    let slugs: Vec<&str> = me.workspaces.iter().map(|w| w.slug.as_str()).collect();
    assert_eq!(slugs, ["a", "b"]);

    let found = db
        .principal_by_session(&secret, ClientInfo::default())
        .await?;
    let found = found.context("signed in")?;
    assert_eq!(db.me(&found).await?, me);
    let stored: (String, i32, bool) = sqlx::query_as(
        "SELECT host(ip), char_length(user_agent),
                expires_at = created_at + interval '180 days'
           FROM sessions WHERE id = $1",
    )
    .bind(found.session_id().0)
    .fetch_one(test_db.pool())
    .await?;
    assert_eq!(stored, ("192.0.2.1".to_owned(), 400, true));
    test_db.close().await
}

/// What it answers with is read before the `COMMIT`. A look after it fails when the database goes away at that
/// moment, and then somebody whose session is stored is told that the server cannot answer.
#[tokio::test]
async fn signing_in_is_answered_when_the_database_is_lost_with_the_commit() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let password = verified(test_db.pool(), &world.both).await?;
    let secret = SecretHash::of(&new_secret());
    test_db.lose_after(Stored::Session).await?;
    let me = db
        .start_session(
            world.both.id,
            &password,
            new_session(&secret),
            EVERYONE,
            None,
        )
        .await?;
    assert!(test_db.is_lost().await?, "nothing was stored");
    assert_eq!(me.user_id, world.both.id);
    assert_eq!(me.workspaces.len(), 2);

    test_db.find_again().await?;
    let found = db
        .principal_by_session(&secret, ClientInfo::default())
        .await?;
    assert_eq!(db.me(&found.context("signed in")?).await?, me);
    test_db.close().await
}

/// A browser keeps its cookie to itself, and the command line writes the secret to a file.
#[tokio::test]
async fn a_session_of_the_command_line_ends_after_twelve_hours() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let password = verified(test_db.pool(), &world.both).await?;
    for (n, kind, lasts_half_a_day) in [
        (1, SessionKind::Browser, true),
        (2, SessionKind::CommandLine, false),
    ] {
        let secret = SecretHash::of(&SessionSecret::from_bytes(&[n; 32]));
        let session = NewSession {
            kind,
            ..new_session(&secret)
        };
        db.start_session(world.both.id, &password, session, EVERYONE, None)
            .await?;
        for (minutes, is_valid) in [(12 * 60 - 1, true), (1, lasts_half_a_day)] {
            sqlx::query("UPDATE sessions SET expires_at = expires_at - make_interval(mins => $1)")
                .bind(minutes)
                .execute(test_db.pool())
                .await?;
            let found = db.principal_by_session(&secret, ClientInfo::default());
            assert_eq!(found.await?.is_some(), is_valid, "{kind:?} {minutes}");
        }
    }
    test_db.close().await
}

/// Between checking a password and storing the session, the account changes in another
/// transaction. The sign-in has to wait for it, and then see it.
#[tokio::test]
async fn a_sign_in_does_not_outlive_a_reset_or_a_disabled_account() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let changes = [
        (
            &world.a.owner,
            "UPDATE users SET password_hash = 'other' WHERE id = $1",
        ),
        (
            &world.a.admin,
            "UPDATE users SET password_hash = NULL WHERE id = $1",
        ),
        (
            &world.a.member,
            "UPDATE users SET disabled_at = now() WHERE id = $1",
        ),
    ];
    for (actor, change) in changes {
        let password = verified(test_db.pool(), actor).await?;
        let mut other = test_db.pool().begin().await?;
        sqlx::query(change)
            .bind(actor.id.0)
            .execute(&mut *other)
            .await?;

        let mut signing_in = JoinSet::new();
        signing_in.spawn({
            let (db, user) = (db.clone(), actor.id);
            async move {
                let secret = SecretHash::of(&new_secret());
                db.start_session(user, &password, new_session(&secret), EVERYONE, None)
                    .await
            }
        });
        still_waits(&test_db, &mut signing_in, 1).await?;
        other.commit().await?;
        let refused = signing_in.join_next().await.context("no task")??;
        assert_eq!(
            refused_as(refused),
            Some(ApiErrorCode::InvalidCredentials),
            "{change}"
        );
        assert_eq!(sessions_of(test_db.pool(), actor).await?, [actor.session]);
    }
    test_db.close().await
}

/// The role goes in another transaction while the sign-in waits for the account. A session made after
/// that would outlive the role until it expires.
#[tokio::test]
async fn an_admin_who_loses_the_role_meanwhile_gets_no_session() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let admins = PasswordSignIn::Admins;
    let (pool, root) = (test_db.pool(), &world.instance_admin);
    let password = verified(pool, root).await?;
    let secret = SecretHash::of(&new_secret());
    db.start_session(root.id, &password, new_session(&secret), admins, None)
        .await?;
    db.end_session(&secret).await?;

    let mut other = pool.begin().await?;
    sqlx::query("UPDATE users SET instance_role = 'user' WHERE id = $1")
        .bind(root.id.0)
        .execute(&mut *other)
        .await?;
    let mut signing_in = JoinSet::new();
    signing_in.spawn({
        let (db, user) = (db.clone(), root.id);
        async move {
            let session = new_session(&secret);
            db.start_session(user, &password, session, admins, None)
                .await
        }
    });
    still_waits(&test_db, &mut signing_in, 1).await?;
    other.commit().await?;
    let refused = signing_in.join_next().await.context("no task")??;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::PasswordSignInOff));
    assert_eq!(sessions_of(pool, root).await?, [root.session]);
    test_db.close().await
}

#[tokio::test]
async fn a_password_of_one_account_does_not_open_another() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pool = test_db.pool();
    let other = PasswordHash::of(&NewPassword::try_from("battery staple".to_owned())?);
    let typed = PasswordInput::try_from("battery staple".to_owned())?;
    let other = other.verify(&typed).context("the right password")?;
    let secret = SecretHash::of(&new_secret());
    let wrong = db.start_session(
        world.outsider.id,
        &other,
        new_session(&secret),
        EVERYONE,
        None,
    );
    assert_eq!(
        refused_as(wrong.await),
        Some(ApiErrorCode::InvalidCredentials)
    );

    let password = verified(pool, &world.outsider).await?;
    let forget = "UPDATE users SET password_hash = NULL WHERE id = $1";
    run(pool, forget, &world.outsider).await?;
    let without = db.start_session(
        world.outsider.id,
        &password,
        new_session(&secret),
        EVERYONE,
        None,
    );
    assert_eq!(
        refused_as(without.await),
        Some(ApiErrorCode::InvalidCredentials)
    );
    assert_eq!(
        sessions_of(pool, &world.outsider).await?,
        [world.outsider.session]
    );
    test_db.close().await
}

#[tokio::test]
async fn signing_out_ends_one_session_and_is_announced() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let mut signals = db.signals();
    let secret = session_hash(&world.a.owner)?;
    db.end_session(&secret).await?;
    let ended = AccountSignal::SessionEnded(world.a.owner.session);
    assert_eq!(*signals.try_recv()?, Committed::Account(vec![ended]));
    assert!(session(&db, &world.a.owner).await?.is_none());
    assert!(session(&db, &world.a.admin).await?.is_some());

    db.end_session(&secret).await?;
    assert!(signals.try_recv().is_err(), "nothing ended the second time");
    test_db.close().await
}

/// Whoever signs in with a browser that is signed in already leaves nothing behind there.
#[tokio::test]
async fn signing_in_ends_the_session_that_the_browser_had() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let ana = &world.both;
    let password = verified(test_db.pool(), ana).await?;
    let (secret, old) = (SecretHash::of(&new_secret()), session_hash(&world.a.guest)?);
    let mut signals = db.signals();
    // Not with a sign-in that fails.
    let other = &world.a.owner;
    let forget = "UPDATE users SET password_hash = NULL WHERE id = $1";
    run(test_db.pool(), forget, other).await?;
    let wrong = db.start_session(
        other.id,
        &password,
        new_session(&secret),
        EVERYONE,
        Some(&old),
    );
    assert_eq!(
        refused_as(wrong.await),
        Some(ApiErrorCode::InvalidCredentials)
    );
    assert!(session(&db, &world.a.guest).await?.is_some());

    let done = db.start_session(
        ana.id,
        &password,
        new_session(&secret),
        EVERYONE,
        Some(&old),
    );
    done.await?;
    assert!(session(&db, &world.a.guest).await?.is_none());
    let ended = AccountSignal::SessionEnded(world.a.guest.session);
    assert_eq!(*signals.try_recv()?, Committed::Account(vec![ended]));
    assert_eq!(sessions_of(test_db.pool(), ana).await?.len(), 2);
    test_db.close().await
}
