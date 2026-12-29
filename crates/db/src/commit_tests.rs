//! Commits whose outcome is not known: one that takes too long, one whose connection breaks, and one
//! whose connection goes silent.

use std::time::Duration;

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use tokio::time::{Instant, timeout};
use zettel_test_support::fixtures::PageWorld;
use zettel_test_support::{Proxy, TestDb};

use super::commit::LIMIT_BEFORE_COMMIT;
use super::tests::{
    PATIENCE, Trigger, mark, marked, next, on_commit, rename, scope, workspace_name, world,
};
use super::*;
use crate::Db;
use crate::connect::connect;
use crate::once::Unnamed;

/// Renames workspace A in a transaction whose commit does not end before the test opens the door.
async fn stalling_commit(test_db: &TestDb, db: &Db, owner: &Scope) -> Result<WorkspaceTx> {
    on_commit(test_db, Trigger::Held).await?;
    let mut tx = db.write_in(owner).await?;
    rename(&mut tx, "Stalled").await?;
    tx.signal(mark(1));
    Ok(tx)
}

#[tokio::test]
async fn a_commit_without_an_answer_resyncs_now_and_again_when_it_lands() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let other = scope(&db, &world.b.owner, world.b.id).await?;
    let tx = stalling_commit(&test_db, &db, &owner).await?;
    let mut signals = db.signals();

    let answer = tx.commit().await;
    assert!(
        matches!(answer, Err(DbError::OutcomeUnknown(_))),
        "{answer:?}"
    );
    assert_eq!(*signals.try_recv()?, Committed::Resync);
    assert_eq!(workspace_name(&db, world.a.id).await?, "Workspace a");

    // Other workspaces go on.
    let mut elsewhere = db.write_in(&other).await?;
    elsewhere.signal(mark(2));
    elsewhere.commit().await?;
    assert_eq!(next(&mut signals).await?, marked(world.b.id, 2));

    test_db.open_door().await?;
    assert_eq!(next(&mut signals).await?, Committed::Resync);
    assert_eq!(workspace_name(&db, world.a.id).await?, "Stalled");
    test_db.close().await
}

/// Whoever waits for the answer has given up by the time a `COMMIT` would have one. So nothing is stored.
#[tokio::test]
async fn a_write_that_took_too_long_is_undone_before_its_commit() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let mut signals = db.signals();
    let mut tx = db.write_in(&owner).await?;
    rename(&mut tx, "Late").await?;
    tx.signal(mark(1));
    let long_ago = LIMIT_BEFORE_COMMIT + Duration::from_millis(1);
    let began = Instant::now().checked_sub(long_ago);
    tx.locked.open.began = began.context("the machine has just started")?;
    let answer = tx.commit().await;
    assert!(matches!(answer, Err(DbError::Unavailable(_))), "{answer:?}");
    assert!(signals.try_recv().is_err(), "it was announced");
    timeout(PATIENCE, db.write_in(&owner)).await??;
    assert_eq!(workspace_name(&db, world.a.id).await?, "Workspace a");
    test_db.close().await
}

#[tokio::test]
async fn a_commit_whose_connection_breaks_resyncs_twice() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let mut tx = stalling_commit(&test_db, &db, &owner).await?;
    let backend: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(tx.conn())
        .await?;
    let mut signals = db.signals();
    let mut commits = JoinSet::new();
    commits.spawn(tx.commit());
    // In the middle of the `COMMIT`, which the trigger holds up for longer than anybody waits.
    test_db.until_at_door(1).await?;
    sqlx::query("SELECT pg_terminate_backend($1)")
        .bind(backend)
        .execute(test_db.pool())
        .await?;
    let answer = commits.join_next().await.context("no task")??;
    assert!(
        matches!(answer, Err(DbError::OutcomeUnknown(_))),
        "{answer:?}"
    );
    assert_eq!(next(&mut signals).await?, Committed::Resync);
    assert_eq!(next(&mut signals).await?, Committed::Resync);
    // The workspace can be written again by the time of the second one.
    timeout(PATIENCE, db.write_in(&owner)).await??;
    test_db.close().await
}

/// Postgres says that the disk has failed, and starts again. The record of the commit may be on the disk, and
/// then it counts. The error of the trigger is certain, which nobody here can know.
#[tokio::test]
async fn an_error_of_the_disk_in_a_commit_leaves_it_open_and_resyncs_twice() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    on_commit(&test_db, Trigger::DiskError).await?;
    let mut tx = db.write_in(&owner).await?;
    rename(&mut tx, "Perhaps").await?;
    tx.signal(mark(1));
    let mut signals = db.signals();
    let answer = tx.commit().await;
    assert!(
        matches!(answer, Err(DbError::OutcomeUnknown(_))),
        "{answer:?}"
    );
    assert_eq!(next(&mut signals).await?, Committed::Resync);
    assert_eq!(next(&mut signals).await?, Committed::Resync);
    test_db.close().await
}

/// Nobody can see the row of a new workspace before its commit lands, so its lock says nothing.
#[tokio::test]
async fn a_stalled_commit_of_a_new_workspace_resyncs_again_only_when_it_lands() -> Result<()> {
    let (test_db, world, db) = world().await?;
    on_commit(&test_db, Trigger::Held).await?;
    sqlx::query(
        "CREATE CONSTRAINT TRIGGER slow_insert AFTER INSERT ON workspaces
         DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION on_commit()",
    )
    .execute(test_db.pool())
    .await?;
    let name = WorkspaceName::try_from("Work".to_owned())?;
    let slug = WorkspaceSlug::from_name("Work");
    let creator = world.instance_admin.id;
    let tx = db.write(Unnamed::Machine).await?.new_workspace(
        &name,
        &slug,
        (creator, InstanceRole::Admin),
    );
    let tx = tx.await?.join(creator, WorkspaceRole::Owner).await?;
    let id = tx.scope().workspace_id();
    let mut signals = db.signals();

    let answer = tx.commit().await;
    assert!(
        matches!(answer, Err(DbError::OutcomeUnknown(_))),
        "{answer:?}"
    );
    assert_eq!(*signals.try_recv()?, Committed::Resync);
    assert!(workspace_name(&db, id).await.is_err(), "it landed already");
    assert!(
        signals.try_recv().is_err(),
        "it resynced again before it landed"
    );
    test_db.open_door().await?;
    assert_eq!(next(&mut signals).await?, Committed::Resync);
    assert_eq!(workspace_name(&db, id).await?, "Work");
    test_db.close().await
}

/// It does not hold the workspace's lock, so that this is free does not mean that the commit is over.
#[tokio::test]
async fn a_stalled_commit_without_the_lock_resyncs_again_only_when_it_lands() -> Result<()> {
    let (test_db, world, db) = world().await?;
    on_commit(&test_db, Trigger::Held).await?;
    sqlx::query(
        "CREATE CONSTRAINT TRIGGER slow_insert AFTER INSERT ON page_doc
         DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION on_commit()",
    )
    .execute(test_db.pool())
    .await?;
    let page = PageWorld::create(&test_db, &world.a).await?.root;
    let mut tx = db.write_apart(world.a.id).await?;
    sqlx::query("INSERT INTO page_doc (workspace_id, page_id, schema_version) VALUES ($1, $2, 1)")
        .bind(world.a.id.0)
        .bind(page.0)
        .execute(tx.conn())
        .await?;
    tx.signal(mark(1));
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let mut signals = db.signals();

    let answer = tx.commit().await;
    assert!(
        matches!(answer, Err(DbError::OutcomeUnknown(_))),
        "{answer:?}"
    );
    assert_eq!(*signals.try_recv()?, Committed::Resync);
    // The others in this workspace go on.
    db.write_in(&owner).await?.commit().await?;
    let is_stored = async || {
        let found = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM page_doc)");
        found.fetch_one(&db.pool).await
    };
    assert!(!is_stored().await?, "it landed already");
    assert!(
        signals.try_recv().is_err(),
        "it resynced again before it landed"
    );
    test_db.open_door().await?;
    assert_eq!(next(&mut signals).await?, Committed::Resync);
    assert!(is_stored().await?);
    test_db.close().await
}

#[tokio::test]
async fn a_write_beside_a_workspace_waits_for_nobody_in_it_and_is_announced() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let busy = db.write_in(&owner).await?;
    let mut signals = db.signals();
    let mut tx = db.write_apart(world.a.id).await?;
    tx.signal(mark(1));
    timeout(PATIENCE, tx.commit()).await??;
    assert_eq!(next(&mut signals).await?, marked(world.a.id, 1));
    drop(busy);
    let mut undone = db.write_apart(world.a.id).await?;
    undone.signal(mark(2));
    drop(undone);
    db.write_apart(world.a.id).await?.commit().await?;
    assert!(signals.try_recv().is_err());
    test_db.close().await
}

#[tokio::test]
async fn a_connection_that_goes_silent_resyncs_twice_and_is_closed() -> Result<()> {
    let (test_db, world, _) = world().await?;
    let proxy = Proxy::start(&test_db).await?;
    let db = Db::from_pool(connect(proxy.options(), 2).await?);
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let mut signals = db.signals();
    on_commit(&test_db, Trigger::Held).await?;
    let mut tx = db.write_in(&owner).await?;
    rename(&mut tx, "Landed").await?;
    let mut commits = JoinSet::new();
    commits.spawn(tx.commit());
    // In the middle of the `COMMIT`: Postgres has it, and has not answered.
    test_db.until_at_door(1).await?;
    proxy.silence();
    test_db.open_door().await?;

    let answer = commits.join_next().await.context("no task")??;
    assert!(
        matches!(answer, Err(DbError::OutcomeUnknown(_))),
        "{answer:?}"
    );
    assert_eq!(next(&mut signals).await?, Committed::Resync);
    assert_eq!(next(&mut signals).await?, Committed::Resync);
    assert_eq!(workspace_name(&db, world.a.id).await?, "Landed");
    // The pool is whole again: both of its connections can be had at once.
    let both = async { tokio::try_join!(db.pool.acquire(), db.pool.acquire()) };
    timeout(PATIENCE, both).await??;
    db.close().await;
    test_db.close().await
}
