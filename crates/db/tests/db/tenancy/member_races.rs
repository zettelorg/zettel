//! What two people do to each other at once. Each has a handle of its own, like two servers with one
//! database: writers with the same handle would queue before they reach Postgres.

use anyhow::Result;
use zettel_api::{ApiErrorCode, WorkspaceRole};
use zettel_db::Db;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::World;

use super::code;
use crate::support::{handle, scope, world};

const ROUNDS: usize = 20;

/// Makes both people owners again.
async fn two_owners(test_db: &TestDb, world: &World) -> Result<()> {
    for actor in [&world.a.owner, &world.both] {
        sqlx::query(
            "INSERT INTO memberships (workspace_id, user_id, role) VALUES ($1, $2, 'owner')
             ON CONFLICT (workspace_id, user_id) DO UPDATE SET role = 'owner'",
        )
        .bind(world.a.id.0)
        .bind(actor.id.0)
        .execute(test_db.pool())
        .await?;
    }
    Ok(())
}

async fn owners(test_db: &TestDb, world: &World) -> Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM memberships WHERE workspace_id = $1 AND role = 'owner'",
    )
    .bind(world.a.id.0)
    .fetch_one(test_db.pool())
    .await?)
}

/// Exactly one of two outcomes is a success, and the other was refused as one of `codes`.
fn one_won(outcomes: [Option<ApiErrorCode>; 2], codes: &[ApiErrorCode]) -> bool {
    match outcomes {
        [None, Some(code)] | [Some(code), None] => codes.contains(&code),
        [None, None] | [Some(_), Some(_)] => false,
    }
}

async fn servers(test_db: &TestDb) -> (Db, Db) {
    (handle(test_db), handle(test_db))
}

#[tokio::test]
async fn two_owners_who_demote_each_other_leave_one() -> Result<()> {
    let (test_db, world, _) = world().await?;
    let (one, two) = servers(&test_db).await;
    for round in 0..ROUNDS {
        two_owners(&test_db, &world).await?;
        let first = scope(&one, &world.a.owner, world.a.id).await?;
        let second = scope(&two, &world.both, world.a.id).await?;
        let role = WorkspaceRole::Admin;
        let (a, b) = tokio::join!(
            one.change_role(&first, world.both.id, role),
            two.change_role(&second, world.a.owner.id, role),
        );
        let won = [a.is_ok(), b.is_ok()];
        assert!(won[0] ^ won[1], "round {round}: {won:?}");
        assert!(one_won([code(a), code(b)], &[ApiErrorCode::Forbidden]));
        assert_eq!(owners(&test_db, &world).await?, 1, "round {round}");
    }
    test_db.close().await
}

#[tokio::test]
async fn two_owners_who_leave_at_once_leave_one() -> Result<()> {
    let (test_db, world, _) = world().await?;
    let (one, two) = servers(&test_db).await;
    for round in 0..ROUNDS {
        two_owners(&test_db, &world).await?;
        let first = scope(&one, &world.a.owner, world.a.id).await?;
        let second = scope(&two, &world.both, world.a.id).await?;
        let (a, b) = tokio::join!(
            one.remove_member(&first, world.a.owner.id),
            two.remove_member(&second, world.both.id),
        );
        let won = [a.is_ok(), b.is_ok()];
        assert!(won[0] ^ won[1], "round {round}: {won:?}");
        assert!(one_won([code(a), code(b)], &[ApiErrorCode::LastOwner]));
        assert_eq!(owners(&test_db, &world).await?, 1, "round {round}");
    }
    test_db.close().await
}

/// Two admins recover a workspace at once: only the first one may.
#[tokio::test]
async fn a_workspace_is_recovered_once() -> Result<()> {
    let (test_db, world, _) = world().await?;
    let (one, two) = servers(&test_db).await;
    sqlx::query("UPDATE memberships SET role = 'admin' WHERE user_id = $1")
        .bind(world.a.member.id.0)
        .execute(test_db.pool())
        .await?;
    sqlx::query("UPDATE users SET disabled_at = now() WHERE id IN ($1, $2)")
        .bind(world.a.owner.id.0)
        .bind(world.both.id.0)
        .execute(test_db.pool())
        .await?;
    let first = scope(&one, &world.a.admin, world.a.id).await?;
    let second = scope(&two, &world.a.member, world.a.id).await?;
    let role = WorkspaceRole::Owner;
    let (a, b) = tokio::join!(
        one.change_role(&first, world.a.admin.id, role),
        two.change_role(&second, world.a.member.id, role),
    );
    assert!(a.is_ok() ^ b.is_ok());
    assert!(one_won([code(a), code(b)], &[ApiErrorCode::Forbidden]));
    assert_eq!(owners(&test_db, &world).await?, 3);
    test_db.close().await
}
