//! Changing one's own password, and what may not change once a session has ended.

use std::time::Duration;

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::{ApiErrorCode, DisplayName, NewPassword, PasswordInput};
use zettel_db::{
    AccountSignal, Committed, Db, DbError, PasswordHash, SessionPrincipal, VerifiedPassword,
};
use zettel_test_support::fixtures::{Actor, ISSUER, PASSWORD};

use crate::support::{refused_as, session, world};

fn new_hash() -> Result<PasswordHash> {
    let new = NewPassword::try_from("battery staple".to_owned())?;
    Ok(PasswordHash::of(&new))
}

async fn verified(db: &Db, principal: &SessionPrincipal) -> Result<VerifiedPassword> {
    let hash = db.own_password_hash(principal).await?;
    let typed = PasswordInput::try_from(PASSWORD.to_owned())?;
    hash.context("no password")?
        .verify(&typed)
        .context("the wrong password")
}

async fn signed_in(db: &Db, actor: &Actor) -> Result<SessionPrincipal> {
    session(db, actor).await?.context("not signed in")
}

#[tokio::test]
async fn a_new_password_shuts_out_whoever_knew_the_old_one() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pool = test_db.pool();
    let ana = &world.outsider;
    let second = ana.elsewhere(pool).await?;
    for actor in [ana, &world.both] {
        actor.connect(pool, ISSUER, None).await?;
        actor.is_connecting(pool, ISSUER).await?;
    }
    let this = signed_in(&db, ana).await?;
    let mut signals = db.signals();
    let new = new_hash()?;
    let old = verified(&db, &this).await?;
    db.change_password(&this, &old, &new).await?;

    assert!(session(&db, ana).await?.is_some());
    assert!(session(&db, &second).await?.is_none());
    let ended = AccountSignal::UserSessionsEnded {
        user_id: ana.id,
        except: Some(ana.session),
    };
    assert_eq!(*signals.try_recv()?, Committed::Account(vec![ended]));
    assert_eq!(db.own_password_hash(&this).await?, Some(new.clone()));
    let left = "SELECT 'link' FROM password_resets WHERE user_id = $1::uuid
                UNION ALL SELECT 'attempt' FROM sso_attempts WHERE user_id = $1::uuid
                UNION ALL SELECT 'question' FROM sso_pending_links WHERE user_id = $1::uuid";
    let of = async |actor: &Actor| test_db.texts(left, &[&actor.id.0.to_string()]).await;
    assert_eq!(of(ana).await?, []);
    assert_eq!(of(&world.both).await?.len(), 2);

    // The proof was for the old password.
    let again = db.change_password(&this, &old, &new).await;
    assert_eq!(refused_as(again), Some(ApiErrorCode::InvalidCredentials));
    test_db.close().await
}

/// What happens to the account in another transaction, while a change of it waits.
const MEANWHILE: [(&str, ApiErrorCode); 4] = [
    // Whoever signs out, or is signed out by the provider, locks the session only.
    (
        "DELETE FROM sessions WHERE user_id = $1",
        ApiErrorCode::Unauthenticated,
    ),
    (
        "UPDATE users SET password_hash = NULL WHERE id = $1",
        ApiErrorCode::InvalidCredentials,
    ),
    (
        "UPDATE users SET disabled_at = now() WHERE id = $1",
        ApiErrorCode::Unauthenticated,
    ),
    (
        "WITH locked AS (SELECT id FROM users WHERE id = $1 FOR NO KEY UPDATE)
         DELETE FROM sessions s USING locked WHERE s.user_id = locked.id",
        ApiErrorCode::Unauthenticated,
    ),
];

#[tokio::test]
async fn a_password_is_not_changed_with_what_was_true_before() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let new = new_hash()?;
    let a = &world.a;
    let people = [&a.guest, &a.owner, &a.admin, &a.member];
    for (actor, (sql, code)) in people.into_iter().zip(MEANWHILE) {
        let this = signed_in(&db, actor).await?;
        let old = verified(&db, &this).await?;
        let mut other = test_db.pool().begin().await?;
        sqlx::query(sql)
            .bind(actor.id.0)
            .execute(&mut *other)
            .await?;
        let mut changing = JoinSet::new();
        let (handle, new) = (db.clone(), new.clone());
        changing.spawn(async move { handle.change_password(&this, &old, &new).await });
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert!(changing.try_join_next().is_none(), "no wait: {sql}");
        other.commit().await?;
        let refused = changing.join_next().await.context("no task")??;
        assert_eq!(refused_as(refused), Some(code), "{sql}");
    }
    test_db.close().await
}

/// Somebody with a stolen cookie sends the head of a request, is signed out, and sends the rest.
#[tokio::test]
async fn a_session_that_has_ended_changes_nothing_any_more() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let ana = &world.both;
    let thief = ana.elsewhere(test_db.pool()).await?;
    let stolen = signed_in(&db, &thief).await?;
    let this = signed_in(&db, ana).await?;
    db.end_other_sessions(&this).await?;

    let name = DisplayName::try_from("Eve".to_owned())?;
    let mut refused: Vec<Result<(), DbError>> = Vec::new();
    refused.push(db.update_profile(&stolen, &name).await.map(drop));
    refused.push(db.end_other_sessions(&stolen).await);
    refused.push(db.end_own_session(&stolen, ana.session).await);
    for result in refused {
        assert_eq!(refused_as(result), Some(ApiErrorCode::Unauthenticated));
    }
    assert_ne!(db.me(&this).await?.display_name, name);
    assert!(session(&db, ana).await?.is_some());
    test_db.close().await
}
