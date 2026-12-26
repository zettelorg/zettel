//! Making a link with which somebody chooses a new password.

use std::time::Duration;

use anyhow::{Context as _, Result};
use sqlx::types::time::OffsetDateTime;
use tokio::task::JoinSet;
use zettel_api::{ApiErrorCode, EmailAddress, ResetToken, Timestamp, UserId};
use zettel_db::{Db, InstanceAdmin, ResetIssuer, SecretHash};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::Actor;

use super::own_reset;
use crate::support::{refused_as, run, session, world};

const DISABLE: &str = "UPDATE users SET disabled_at = now() WHERE id = $1";

fn token(byte: u8) -> SecretHash<ResetToken> {
    SecretHash::of(&ResetToken::from_bytes(&[byte; 32]))
}

async fn admin(db: &Db, actor: &Actor) -> Result<InstanceAdmin> {
    let session = session(db, actor).await?.context("not signed in")?;
    session.instance_admin().context("not an admin")
}

/// `<made by>: <hours left>` for each link of the account.
async fn links(db: &TestDb, user: UserId) -> Result<Vec<String>> {
    let sql = "SELECT concat(a.display_name, ': ', round(extract(epoch FROM r.expires_at - now()) / 3600))
                 FROM password_resets r LEFT JOIN users a ON a.id = r.created_by
                WHERE r.user_id = $1::uuid";
    let links = db.texts(sql, &[&user.0.to_string()]).await?;
    Ok(links.into_iter().flatten().collect())
}

#[tokio::test]
async fn a_new_link_takes_the_place_of_the_old_one_and_is_logged() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let root = admin(&db, &world.instance_admin).await?;
    let ana = &world.a.member;
    let by_admin = ResetIssuer::Admin(&root, ana.id);
    let expires_at = db.create_reset(by_admin, &token(1)).await?;
    assert_eq!(links(&test_db, ana.id).await?, ["Root: 24"]);
    let stored: OffsetDateTime =
        sqlx::query_scalar("SELECT expires_at FROM password_resets WHERE user_id = $1")
            .bind(ana.id.0)
            .fetch_one(test_db.pool())
            .await?;
    assert_eq!(Timestamp::from(stored), expires_at);
    assert!(db.reset_link_valid(&token(1)).await?);

    let email = EmailAddress::try_from(ana.email.clone())?;
    db.create_reset(ResetIssuer::CommandLine(&email), &token(2))
        .await?;
    assert_eq!(links(&test_db, ana.id).await?, [": 24"]);
    assert!(!db.reset_link_valid(&token(1)).await?);
    assert!(db.reset_link_valid(&token(2)).await?);

    let log = "SELECT concat(l.action, ' ', s.display_name, ' by ', a.display_name)
                 FROM instance_audit_log l JOIN users s ON s.id = l.subject_id
                 LEFT JOIN users a ON a.id = l.actor_id ORDER BY l.id";
    let log = test_db.texts(log, &[]).await?;
    let lines = [
        "reset_link_created member-a by Root",
        "reset_link_created member-a by ",
    ];
    assert_eq!(log, lines.map(|line| Some(line.to_owned())));
    test_db.close().await
}

#[tokio::test]
async fn a_link_is_only_for_an_account_that_can_use_it() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let root = admin(&db, &world.instance_admin).await?;
    let ana = &world.a.member;
    let unknown = ResetIssuer::Admin(&root, UserId::generate());
    let unknown = db.create_reset(unknown, &token(1)).await;
    assert_eq!(refused_as(unknown), Some(ApiErrorCode::NotFound));
    let nobody = EmailAddress::try_from("nobody@example.org".to_owned())?;
    let nobody = ResetIssuer::CommandLine(&nobody);
    let nobody = db.create_reset(nobody, &token(1)).await;
    assert_eq!(refused_as(nobody), Some(ApiErrorCode::NotFound));

    db.create_reset(ResetIssuer::Admin(&root, ana.id), &token(1))
        .await?;
    run(test_db.pool(), DISABLE, ana).await?;
    assert!(!db.reset_link_valid(&token(1)).await?);
    let email = EmailAddress::try_from(ana.email.clone())?;
    for by in [
        ResetIssuer::Admin(&root, ana.id),
        ResetIssuer::CommandLine(&email),
    ] {
        let disabled = db.create_reset(by, &token(2)).await;
        assert_eq!(refused_as(disabled), Some(ApiErrorCode::Conflict));
    }
    let expire = "UPDATE password_resets SET expires_at = now() WHERE user_id = $1";
    run(test_db.pool(), expire, &world.outsider).await?;
    let link = ResetToken::try_from(world.reset_token.clone())?;
    assert!(!db.reset_link_valid(&SecretHash::of(&link)).await?);
    test_db.close().await
}

/// Disabling an account deletes its link. One that is being made meanwhile would be left over, and
/// work again once the account is enabled.
#[tokio::test]
async fn a_link_waits_for_an_account_that_is_being_disabled() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let root = admin(&db, &world.instance_admin).await?;
    let user = world.a.member.id;
    let mut disabling = test_db.pool().begin().await?;
    sqlx::query(DISABLE)
        .bind(user.0)
        .execute(&mut *disabling)
        .await?;
    let mut making = JoinSet::new();
    let handle = db.clone();
    making.spawn(async move {
        let by = ResetIssuer::Admin(&root, user);
        handle.create_reset(by, &token(1)).await
    });
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(making.try_join_next().is_none(), "it did not wait");
    disabling.commit().await?;
    let refused = making.join_next().await.context("no task")??;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Conflict));
    assert_eq!(links(&test_db, user).await?, [""; 0]);
    test_db.close().await
}

/// An admin sends the request, and is removed before it gets its turn.
#[tokio::test]
async fn somebody_who_is_no_admin_any_more_makes_no_link() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let user = world.a.member.id;
    for change in [
        "UPDATE users SET instance_role = 'user' WHERE id = $1",
        "UPDATE users SET instance_role = 'admin', disabled_at = now() WHERE id = $1",
    ] {
        let enable = "UPDATE users SET instance_role = 'admin', disabled_at = NULL WHERE id = $1";
        run(test_db.pool(), enable, &world.instance_admin).await?;
        let root = admin(&db, &world.instance_admin).await?;
        let mut removing = test_db.pool().begin().await?;
        sqlx::query("SELECT 1 FROM instance_settings FOR UPDATE")
            .execute(&mut *removing)
            .await?;
        sqlx::query(change)
            .bind(world.instance_admin.id.0)
            .execute(&mut *removing)
            .await?;
        let mut making = JoinSet::new();
        let handle = db.clone();
        making.spawn(async move {
            let by = ResetIssuer::Admin(&root, user);
            handle.create_reset(by, &token(1)).await
        });
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert!(making.try_join_next().is_none(), "it did not wait");
        removing.commit().await?;
        let refused = making.join_next().await.context("no task")??;
        assert_eq!(
            refused_as(refused),
            Some(ApiErrorCode::Forbidden),
            "{change}"
        );
        assert_eq!(links(&test_db, user).await?, [""; 0]);
    }
    test_db.close().await
}

/// An intruder holds an admin's session, and the admin takes the account back meanwhile. A link that
/// is stored after that would give it to the intruder again.
#[tokio::test]
async fn an_admin_whose_own_password_is_being_reset_makes_no_link() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let ana = &world.instance_admin;
    let intruder = admin(&db, ana).await?;
    let resetting = own_reset(&test_db, ana).await?;
    let mut making = JoinSet::new();
    let (handle, user) = (db.clone(), ana.id);
    making.spawn(async move {
        let by = ResetIssuer::Admin(&intruder, user);
        handle.create_reset(by, &token(1)).await
    });
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(making.try_join_next().is_none(), "it did not wait");
    resetting.commit().await?;
    let refused = making.join_next().await.context("no task")??;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Forbidden));
    assert_eq!(links(&test_db, user).await?, [""; 0]);
    test_db.close().await
}
