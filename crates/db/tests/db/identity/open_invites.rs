//! What a password reset does to the invites that the account has made. Whoever held the account may
//! have made one, to come back in with.

use anyhow::{Context as _, Result};
use sqlx::{Postgres, Transaction};
use tokio::task::JoinSet;
use zettel_api::{
    ApiErrorCode, InviteLabel, InviteLifetime, InviteRole, InviteToken, NewInvite, NewPassword,
    ResetToken,
};
use zettel_db::{Db, Invitee, PasswordHash, SecretHash};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, World};

use super::still_waits;
use crate::support::{refused_as, run, scope, session, world};

fn reset(db: &Db, world: &World) -> Result<JoinSet<Result<(), zettel_db::DbError>>> {
    let token = SecretHash::of(&ResetToken::try_from(world.reset_token.clone())?);
    let new = PasswordHash::of(&NewPassword::try_from("battery staple".to_owned())?);
    let db = db.clone();
    let mut resetting = JoinSet::new();
    resetting.spawn(async move { db.reset_password(&token, &new, None).await.map(drop) });
    Ok(resetting)
}

/// The world with its reset link for the admin of A, who has made the open invite there.
async fn admin_can_reset() -> Result<(TestDb, World, Db)> {
    let (test_db, world, db) = world().await?;
    let give = "UPDATE password_resets SET user_id = $1";
    run(test_db.pool(), give, &world.a.admin).await?;
    Ok((test_db, world, db))
}

fn invite_token(world: &World) -> Result<SecretHash<InviteToken>> {
    Ok(SecretHash::of(&InviteToken::try_from(
        world.a.invite_token.clone(),
    )?))
}

/// Holds up whoever writes in a log, which is the last thing a transaction does before its commit.
async fn hold(db: &TestDb, sql: &'static str) -> Result<Transaction<'static, Postgres>> {
    let mut tx = db.pool().begin().await?;
    sqlx::query(sql).execute(&mut *tx).await?;
    Ok(tx)
}

const RESETS: &str = "LOCK TABLE instance_audit_log IN SHARE MODE";
const WORKSPACE_WRITES: &str = "LOCK TABLE audit_log IN SHARE MODE";

/// `<slug>: <what happened> by <who>`, for the lines about invites that were not made just now.
async fn log(db: &TestDb) -> Result<Vec<String>> {
    let sql = "SELECT concat(w.slug, ': ', l.action, ' by ', a.display_name)
                 FROM audit_log l JOIN workspaces w ON w.id = l.workspace_id
                 JOIN users a ON a.id = l.actor_id
                WHERE l.action <> 'invite_created' ORDER BY w.slug, l.id";
    Ok(db.texts(sql, &[]).await?.into_iter().flatten().collect())
}

/// Who made the invites that are still there.
async fn makers(db: &TestDb) -> Result<Vec<String>> {
    let sql = "SELECT concat(w.slug, ': ', u.display_name) FROM invites i
                 JOIN workspaces w ON w.id = i.workspace_id JOIN users u ON u.id = i.created_by
                ORDER BY 1";
    Ok(db.texts(sql, &[]).await?.into_iter().flatten().collect())
}

async fn is_member(db: &TestDb, world: &World, actor: &Actor) -> Result<bool> {
    let sql = "SELECT '1' FROM memberships WHERE workspace_id = $1::uuid AND user_id = $2::uuid";
    let ids = [world.a.id.0.to_string(), actor.id.0.to_string()];
    Ok(!db.texts(sql, &[&ids[0], &ids[1]]).await?.is_empty())
}

#[tokio::test]
async fn a_reset_ends_the_open_invites_of_the_account_everywhere() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let both = &world.both;
    let give = "UPDATE password_resets SET user_id = $1";
    run(test_db.pool(), give, both).await?;
    let new = NewInvite {
        role: InviteRole::Admin,
        label: InviteLabel::try_from(String::new())?,
        lifetime: InviteLifetime::Month,
    };
    for (byte, fixture) in [(1, &world.a), (2, &world.b), (3, &world.b)] {
        let owner = scope(&db, both, fixture.id).await?;
        let token = SecretHash::of(&InviteToken::from_bytes(&[byte; 32]));
        db.create_invite(&owner, &new, &token).await?;
    }
    // This one has done its work.
    let accepted = "UPDATE invites SET accepted_at = now()
                     WHERE token_sha256 = sha256(convert_to($1, 'UTF8'))";
    let used = InviteToken::from_bytes(&[3; 32]);
    assert_eq!(test_db.run(accepted, &[used.expose()]).await?, 1);
    let left = ["a: Both", "a: admin-a", "b: Both", "b: Both", "b: admin-b"];
    assert_eq!(makers(&test_db).await?, left);

    reset(&db, &world)?
        .join_next()
        .await
        .context("no task")???;

    let left = ["a: admin-a", "b: Both", "b: admin-b"];
    assert_eq!(makers(&test_db).await?, left);
    let lines = ["a: invite_revoked by Both", "b: invite_revoked by Both"];
    assert_eq!(log(&test_db).await?, lines);
    let open = InviteToken::from_bytes(&[1; 32]);
    let open = db.preview_invite(&SecretHash::of(&open), None).await;
    assert_eq!(refused_as(open), Some(ApiErrorCode::LinkInvalid));
    test_db.close().await
}

#[tokio::test]
async fn nobody_joins_with_an_invite_that_a_reset_ends() -> Result<()> {
    let (test_db, world, db) = admin_can_reset().await?;
    let guest = session(&db, &world.outsider).await?.context("signed in")?;
    let token = invite_token(&world)?;
    let log = hold(&test_db, RESETS).await?;
    let mut resetting = reset(&db, &world)?;
    still_waits(&test_db, &mut resetting, 1).await?;
    let mut joining = JoinSet::new();
    let handle = db.clone();
    joining.spawn(async move {
        let invitee = Invitee::Current(&guest);
        handle.accept_invite(&token, invitee).await.map(drop)
    });
    still_waits(&test_db, &mut joining, 2).await?;
    log.commit().await?;

    resetting.join_next().await.context("no task")???;
    let refused = joining.join_next().await.context("no task")??;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::LinkInvalid));
    assert!(!is_member(&test_db, &world, &world.outsider).await?);
    test_db.close().await
}

#[tokio::test]
async fn whoever_joined_before_the_reset_stays() -> Result<()> {
    let (test_db, world, db) = admin_can_reset().await?;
    let guest = session(&db, &world.outsider).await?.context("signed in")?;
    let token = invite_token(&world)?;
    let held = hold(&test_db, WORKSPACE_WRITES).await?;
    let mut joining = JoinSet::new();
    let handle = db.clone();
    joining.spawn(async move {
        let invitee = Invitee::Current(&guest);
        handle.accept_invite(&token, invitee).await.map(drop)
    });
    still_waits(&test_db, &mut joining, 1).await?;
    let mut resetting = reset(&db, &world)?;
    still_waits(&test_db, &mut resetting, 2).await?;
    held.commit().await?;

    joining.join_next().await.context("no task")???;
    resetting.join_next().await.context("no task")???;
    assert!(is_member(&test_db, &world, &world.outsider).await?);
    // It was used, so it was not open any more.
    assert_eq!(makers(&test_db).await?, ["a: admin-a", "b: admin-b"]);
    assert_eq!(log(&test_db).await?, ["a: member_joined by Outsider"]);
    test_db.close().await
}

/// The owner makes the admin's invite their own by renewing it.
#[tokio::test]
async fn an_invite_is_renewed_before_the_reset_or_not_at_all() -> Result<()> {
    for reset_is_first in [true, false] {
        let (test_db, world, db) = admin_can_reset().await?;
        let owner = scope(&db, &world.a.owner, world.a.id).await?;
        let renew = |tasks: &mut JoinSet<_>| {
            let (db, owner, id) = (db.clone(), owner.clone(), world.a.invite);
            tasks.spawn(async move {
                let token = SecretHash::of(&InviteToken::from_bytes(&[4; 32]));
                db.renew_invite_link(&owner, id, &token).await.map(drop)
            });
        };
        let mut renewing = JoinSet::new();
        let (held, mut resetting) = if reset_is_first {
            let held = hold(&test_db, RESETS).await?;
            let mut resetting = reset(&db, &world)?;
            still_waits(&test_db, &mut resetting, 1).await?;
            renew(&mut renewing);
            still_waits(&test_db, &mut renewing, 2).await?;
            (held, resetting)
        } else {
            let held = hold(&test_db, WORKSPACE_WRITES).await?;
            renew(&mut renewing);
            still_waits(&test_db, &mut renewing, 1).await?;
            let mut resetting = reset(&db, &world)?;
            still_waits(&test_db, &mut resetting, 2).await?;
            (held, resetting)
        };
        held.commit().await?;

        resetting.join_next().await.context("no task")???;
        let renewed = renewing.join_next().await.context("no task")??;
        let (refused, line, left) = if reset_is_first {
            let line = "a: invite_revoked by admin-a";
            (Some(ApiErrorCode::NotFound), line, &["b: admin-b"][..])
        } else {
            let line = "a: invite_link_renewed by owner-a";
            (None, line, &["a: owner-a", "b: admin-b"][..])
        };
        if refused.is_none() {
            renewed?;
        } else {
            assert_eq!(refused_as(renewed), refused);
        }
        assert_eq!(log(&test_db).await?, [line]);
        assert_eq!(makers(&test_db).await?, left);
        test_db.close().await?;
    }
    Ok(())
}
