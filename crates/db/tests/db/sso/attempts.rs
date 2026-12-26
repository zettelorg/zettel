//! An attempt works once, for a while, and only as long as what it rests on.

use std::time::{Duration, SystemTime};

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::{ApiErrorCode, InstanceRole, ReturnPath};
use zettel_db::sso::{NewPurpose, SsoPurpose};
use zettel_test_support::fixtures::{Actor, ISSUER};

use super::support::{Server, state};
use crate::identity::sessions::verified;
use crate::support::{refused_as, run};

fn home() -> Result<ReturnPath> {
    Ok("/w/family".to_owned().try_into()?)
}

#[tokio::test]
async fn an_attempt_comes_back_once_and_says_what_it_was_for() -> Result<()> {
    let server = Server::new().await?;
    let (db, home) = (&server.db, home()?);
    let ana = server.principal(&server.ana).await?;
    let password = verified(server.test.pool(), &server.ana).await?;
    let purposes = [
        NewPurpose::SignIn(&home),
        NewPurpose::Again(&home),
        NewPurpose::Link(&ana),
        NewPurpose::PasswordLink(server.ana.id, &password),
    ];
    for (n, purpose) in (1..).zip(purposes) {
        let before = SystemTime::now();
        db.begin_sso(&state(n), ISSUER, purpose).await?;
        assert!(
            db.take_sso_attempt(&state(n), "https://elsewhere.example.org/")
                .await?
                .is_none(),
            "it went to another provider"
        );
        assert!(db.take_sso_attempt(&state(99), ISSUER).await?.is_none());
        let attempt = db
            .take_sso_attempt(&state(n), ISSUER)
            .await?
            .context("none")?;
        let apart = match attempt.began.duration_since(before) {
            Ok(apart) => apart,
            Err(earlier) => earlier.duration(),
        };
        assert!(apart < Duration::from_secs(5), "{apart:?}");
        let same = match (&attempt.purpose, purpose) {
            (SsoPurpose::SignIn(path), NewPurpose::SignIn(_))
            | (SsoPurpose::Again(path), NewPurpose::Again(_)) => *path == home,
            (SsoPurpose::Link(_), NewPurpose::Link(_))
            | (SsoPurpose::PasswordLink(_), NewPurpose::PasswordLink(..)) => true,
            _ => false,
        };
        assert!(same, "{purpose:?} came back as {attempt:?}");
        assert!(db.take_sso_attempt(&state(n), ISSUER).await?.is_none());
    }
    server.test.close().await
}

#[tokio::test]
async fn of_two_callbacks_at_once_one_finds_the_attempt() -> Result<()> {
    let server = Server::new().await?;
    let home = home()?;
    for n in 0..10 {
        let purpose = NewPurpose::SignIn(&home);
        server.db.begin_sso(&state(n), ISSUER, purpose).await?;
        let mut both = JoinSet::new();
        for _ in 0..2 {
            let db = server.db.clone();
            both.spawn(async move { db.take_sso_attempt(&state(n), ISSUER).await });
        }
        let mut found = 0;
        while let Some(taken) = both.join_next().await {
            found += usize::from(taken??.is_some());
        }
        assert_eq!(found, 1);
    }
    server.test.close().await
}

#[tokio::test]
async fn an_attempt_ends_after_ten_minutes_and_the_next_one_clears_it_away() -> Result<()> {
    let server = Server::new().await?;
    let (db, home) = (&server.db, home()?);
    db.begin_sso(&state(1), ISSUER, NewPurpose::SignIn(&home))
        .await?;
    let lasts = "SELECT (expires_at - created_at)::text FROM sso_attempts";
    let lasts = server.test.texts(lasts, &[]).await?;
    assert_eq!(lasts, [Some("00:10:00".to_owned())]);
    let expire = "UPDATE sso_attempts SET expires_at = now()";
    server.test.run(expire, &[]).await?;
    assert!(db.take_sso_attempt(&state(1), ISSUER).await?.is_none());

    db.begin_sso(&state(2), ISSUER, NewPurpose::SignIn(&home))
        .await?;
    assert_eq!(server.count("SELECT purpose FROM sso_attempts").await?, 1);
    server.test.close().await
}

/// Each of these ends an attempt that is under way, and keeps a new one from being made with the
/// same proof.
#[tokio::test]
async fn an_attempt_to_connect_dies_with_what_it_rests_on() -> Result<()> {
    for (end, by_session, by_password) in [
        (
            "DELETE FROM sessions WHERE user_id = $1",
            Some(ApiErrorCode::Unauthenticated),
            None,
        ),
        (
            "UPDATE users SET disabled_at = now() WHERE id = $1",
            Some(ApiErrorCode::Unauthenticated),
            Some(ApiErrorCode::InvalidCredentials),
        ),
        (
            "UPDATE users SET password_hash = NULL WHERE id = $1",
            None,
            Some(ApiErrorCode::InvalidCredentials),
        ),
        (
            "INSERT INTO identities (issuer, subject, user_id)
             VALUES ('https://auth.example.org/application/o/zettel/', 'x', $1)",
            None,
            Some(ApiErrorCode::Conflict),
        ),
    ] {
        let server = Server::new().await?;
        let (db, ana) = (&server.db, &server.ana);
        let principal = server.principal(ana).await?;
        let password = verified(server.test.pool(), ana).await?;
        run(server.test.pool(), end, ana).await?;
        let link = db
            .begin_sso(&state(1), ISSUER, NewPurpose::Link(&principal))
            .await;
        assert_eq!(refused_as(link), by_session, "{end}");
        let purpose = NewPurpose::PasswordLink(ana.id, &password);
        let link = db.begin_sso(&state(2), ISSUER, purpose).await;
        assert_eq!(refused_as(link), by_password, "{end}");
        server.test.close().await?;
    }

    let server = Server::new().await?;
    let principal = server.principal(&server.ana).await?;
    let link = NewPurpose::Link(&principal);
    server.db.begin_sso(&state(1), ISSUER, link).await?;
    let sign_out = "DELETE FROM sessions WHERE user_id = $1";
    run(server.test.pool(), sign_out, &server.ana).await?;
    assert!(
        server
            .db
            .take_sso_attempt(&state(1), ISSUER)
            .await?
            .is_none()
    );
    server.test.close().await
}

/// The reset commits while the password's owner is being looked up.
#[tokio::test]
async fn an_attempt_waits_for_a_reset_and_is_not_made() -> Result<()> {
    let server = Server::new().await?;
    let password = verified(server.test.pool(), &server.ana).await?;
    let mut reset = server.test.pool().begin().await?;
    sqlx::query("UPDATE users SET password_hash = 'other' WHERE id = $1")
        .bind(server.ana.id.0)
        .execute(&mut *reset)
        .await?;
    let mut starting = JoinSet::new();
    starting.spawn({
        let (db, ana) = (server.db.clone(), server.ana.id);
        async move {
            let purpose = NewPurpose::PasswordLink(ana, &password);
            db.begin_sso(&state(1), ISSUER, purpose).await
        }
    });
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(starting.try_join_next().is_none(), "it did not wait");
    reset.commit().await?;
    let refused = starting.join_next().await.context("no task")??;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::InvalidCredentials));
    server.test.close().await
}

/// How long ago the session began, and the login at the provider behind it.
#[tokio::test]
async fn connecting_an_account_needs_recent_proof() -> Result<()> {
    let server = Server::new().await?;
    let pool = server.test.pool();
    for (n, (session, login, recent)) in (0..).zip([
        ("14 minutes", None, true),
        ("16 minutes", None, false),
        ("1 minute", Some(Some("2 minutes")), true),
        ("1 minute", Some(Some("16 minutes")), false),
        ("16 minutes", Some(Some("16 minutes")), false),
        ("1 minute", Some(None), false),
    ]) {
        let actor = Actor::create(pool, &format!("p{n}"), InstanceRole::User).await?;
        let id = actor.session.0.to_string();
        let age = "UPDATE sessions SET created_at = now() - $2::text::interval WHERE id = $1::uuid";
        server.test.run(age, &[&id, session]).await?;
        if let Some(login) = login {
            actor.connect(pool, ISSUER, None).await?;
            actor.began_at(pool, ISSUER).await?;
            if let Some(ago) = login {
                let age = "UPDATE sso_sessions SET auth_time = now() - $2::text::interval
                            WHERE session_id = $1::uuid";
                server.test.run(age, &[&id, ago]).await?;
            }
        }
        let principal = server.principal(&actor).await?;
        let link = NewPurpose::Link(&principal);
        let begun = server.db.begin_sso(&state(n), ISSUER, link).await;
        let expected = (!recent).then_some(ApiErrorCode::Reauthenticate);
        assert_eq!(refused_as(begun), expected, "{session}, {login:?}");
    }
    server.test.close().await
}
