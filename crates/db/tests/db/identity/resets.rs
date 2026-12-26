//! Choosing a new password with a link.

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::{
    ApiErrorCode, ApiTokenId, EmailAddress, NewPassword, PasswordInput, PasswordSignIn,
    ResetAccount, ResetToken, SessionKind, TokenScope,
};
use zettel_db::{AccountSignal, Committed, NewSession, PasswordHash, SecretHash, SessionSecret};
use zettel_test_support::fixtures::ISSUER;

use super::still_waits;
use crate::support::{refused_as, run, session, world};

const NEW: &str = "battery staple";

fn new_hash() -> Result<PasswordHash> {
    Ok(PasswordHash::of(&NewPassword::try_from(NEW.to_owned())?))
}

fn link(token: &str) -> Result<SecretHash<ResetToken>> {
    Ok(SecretHash::of(&ResetToken::try_from(token.to_owned())?))
}

/// `outsider` has the link, joins workspace A here, and is connected to a provider.
#[tokio::test]
async fn a_reset_shuts_out_everybody_who_was_in() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pool = test_db.pool();
    let (ana, other) = (&world.outsider, &world.a.owner);
    let member = "INSERT INTO memberships (workspace_id, user_id, role)
                  VALUES ($1::uuid, $2::uuid, 'member')";
    let ids = [world.a.id.0.to_string(), ana.id.0.to_string()];
    test_db.run(member, &[&ids[0], &ids[1]]).await?;
    for actor in [ana, other] {
        world.a.api_token(&test_db, actor, TokenScope::Read).await?;
        actor.connect(pool, ISSUER, Some("admins")).await?;
        actor.began_at(pool, ISSUER).await?;
        actor.is_connecting(pool, ISSUER).await?;
    }
    let second = ana.elsewhere(pool).await?;
    let mut signals = db.signals();

    let link = link(&world.reset_token)?;
    let done = db.reset_password(&link, &new_hash()?, None).await?;
    assert_eq!(done, ResetAccount::Enabled);

    for actor in [ana, &second] {
        assert!(session(&db, actor).await?.is_none());
    }
    let left = "SELECT kind || ' ' || user_id FROM (
                  SELECT 'token', user_id FROM api_tokens
                  UNION ALL SELECT 'identity', user_id FROM identities
                  UNION ALL SELECT 'attempt', user_id FROM sso_attempts
                  UNION ALL SELECT 'question', user_id FROM sso_pending_links
                  UNION ALL SELECT 'link', user_id FROM password_resets) AS t(kind, user_id)
                 WHERE user_id IN ($1::uuid, $2::uuid) ORDER BY 1";
    let owner = other.id.0.to_string();
    let left = test_db.texts(left, &[&ids[1], &owner]).await?;
    let expected = ["attempt", "identity", "question", "token"];
    assert_eq!(left, expected.map(|kind| Some(format!("{kind} {owner}"))));
    assert!(session(&db, other).await?.is_some());

    let stored = "SELECT password_hash FROM users WHERE id = $1::uuid";
    let stored = test_db.texts(stored, &[&ids[1]]).await?.remove(0);
    let stored = PasswordHash::try_from(stored.context("no password")?)?;
    assert!(
        stored
            .verify(&PasswordInput::try_from(NEW.to_owned())?)
            .is_some()
    );

    let Committed::Account(told) = (*signals.try_recv()?).clone() else {
        anyhow::bail!("not about an account");
    };
    let all = AccountSignal::UserSessionsEnded {
        user_id: ana.id,
        except: None,
    };
    assert_eq!(told.first(), Some(&all));
    assert!(
        matches!(told[1..], [AccountSignal::TokenEnded(_)]),
        "{told:?}"
    );
    let log = "SELECT action || ' ' || (actor_id = subject_id) FROM instance_audit_log";
    let log = test_db.texts(log, &[]).await?;
    assert_eq!(log, [Some("password_reset true".to_owned())]);

    let again = db.reset_password(&link, &new_hash()?, None).await;
    assert_eq!(refused_as(again), Some(ApiErrorCode::LinkInvalid));
    test_db.close().await
}

/// An intruder makes a token while the reset is under way. Whoever makes one holds a lock on the
/// session they use, so the reset waits, and must then see the token.
#[tokio::test]
async fn a_token_made_during_a_reset_does_not_survive_it() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let ana = &world.a.member;
    let give = "UPDATE password_resets SET user_id = $1";
    run(test_db.pool(), give, ana).await?;

    let mut intruder = test_db.pool().begin().await?;
    sqlx::query("SELECT 1 FROM sessions WHERE id = $1 FOR SHARE")
        .bind(ana.session.0)
        .execute(&mut *intruder)
        .await?;
    let mut resetting = JoinSet::new();
    resetting.spawn({
        let (db, link, new) = (db.clone(), link(&world.reset_token)?, new_hash()?);
        async move { db.reset_password(&link, &new, None).await }
    });
    still_waits(&test_db, &mut resetting, 1).await?;
    sqlx::query(
        "INSERT INTO api_tokens
            (workspace_id, id, user_id, name, token_sha256, last_four, scope, expires_at)
         VALUES ($1, $2, $3, 'Late', sha256('late'), 'late', 'write', now() + interval '1 day')",
    )
    .bind(world.a.id.0)
    .bind(ApiTokenId::generate().0)
    .bind(ana.id.0)
    .execute(&mut *intruder)
    .await?;
    intruder.commit().await?;
    resetting.join_next().await.context("no task")???;

    let left = "SELECT name FROM api_tokens WHERE user_id = $1::uuid";
    let left = test_db.texts(left, &[&ana.id.0.to_string()]).await?;
    assert_eq!(left, []);
    test_db.close().await
}

#[tokio::test]
async fn a_link_that_cannot_be_used_changes_nothing() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let ana = &world.outsider;
    let new = new_hash()?;
    let good = link(&world.reset_token)?;
    let unknown = SecretHash::of(&ResetToken::from_bytes(&[9; 32]));
    assert_eq!(
        refused_as(db.reset_password(&unknown, &new, None).await),
        Some(ApiErrorCode::LinkInvalid)
    );
    let expire = "UPDATE password_resets SET expires_at = now() WHERE user_id = $1";
    run(test_db.pool(), expire, ana).await?;
    let refused = db.reset_password(&good, &new, None).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::LinkInvalid));
    assert!(session(&db, ana).await?.is_some());
    let extend =
        "UPDATE password_resets SET expires_at = now() + interval '1 day' WHERE user_id = $1";
    run(test_db.pool(), extend, ana).await?;
    db.reset_password(&good, &new, None).await?;
    test_db.close().await
}

#[tokio::test]
async fn a_link_works_once_also_for_two_at_a_time() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let (link, new) = (link(&world.reset_token)?, new_hash()?);
    let mut both = JoinSet::new();
    for _ in 0..2 {
        let (db, new) = (db.clone(), new.clone());
        both.spawn(async move { db.reset_password(&link, &new, None).await });
    }
    let mut refused = Vec::new();
    while let Some(done) = both.join_next().await {
        refused.extend(refused_as(done?));
    }
    assert_eq!(refused, [ApiErrorCode::LinkInvalid]);
    test_db.close().await
}

/// Whoever uses the link knows the new password, and still does not get in before an admin says so.
#[tokio::test]
async fn a_reset_does_not_enable_the_account() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let ana = &world.outsider;
    let disable = "UPDATE users SET disabled_at = now() WHERE id = $1";
    run(test_db.pool(), disable, ana).await?;
    let new = new_hash()?;
    let done = db
        .reset_password(&link(&world.reset_token)?, &new, None)
        .await?;
    assert_eq!(done, ResetAccount::Disabled);

    let email = EmailAddress::try_from(ana.email.clone())?;
    assert!(db.password_hash(&email).await?.is_none(), "it is enabled");
    let typed = PasswordInput::try_from(NEW.to_owned())?;
    let typed = new.verify(&typed).context("the new password")?;
    let secret = SecretHash::of(&SessionSecret::from_bytes(&[7; 32]));
    let session = NewSession {
        token: &secret,
        ip: None,
        user_agent: None,
        kind: SessionKind::Browser,
    };
    let everyone = PasswordSignIn::Everyone;
    let signed_in = db.start_session(ana.id, &typed, session, everyone, None);
    let refused = refused_as(signed_in.await);
    assert_eq!(refused, Some(ApiErrorCode::InvalidCredentials));

    let enable = "UPDATE users SET disabled_at = NULL WHERE id = $1";
    run(test_db.pool(), enable, ana).await?;
    let (_, stored) = db.password_hash(&email).await?.context("enabled")?;
    assert_eq!(stored, new);
    test_db.close().await
}
