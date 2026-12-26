//! These are here and not in `tests/` because they open transactions, which nothing outside this
//! crate can do.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use tokio::sync::{broadcast, oneshot};
use tokio::task::JoinSet;
use tokio::time::timeout;
use uuid::Uuid;
use zettel_api::{ApiErrorCode, UserId, WorkspaceId, WorkspaceRole};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, World};

use super::*;
use crate::{ClientInfo, SecretHash, SessionSecret};

/// Long enough for a statement to reach a lock and wait for it.
const A_MOMENT: Duration = Duration::from_millis(150);
const PATIENCE: Duration = Duration::from_secs(10);

async fn world() -> Result<(TestDb, World, Db)> {
    let test_db = TestDb::new().await?;
    let world = World::create(&test_db).await?;
    let db = Db::from_pool(test_db.pool().clone());
    Ok((test_db, world, db))
}

async fn scope(db: &Db, actor: &Actor, workspace: WorkspaceId) -> Result<Scope> {
    let secret = SessionSecret::parse(&actor.session_token).context("not a secret")?;
    let session = db
        .principal_by_session(&SecretHash::of(&secret), ClientInfo::default())
        .await?
        .context("not signed in")?;
    Ok(db.enter(&session.into(), workspace).await?)
}

/// A signal that tells commits apart in these tests.
fn mark(n: u128) -> WorkspaceSignal {
    WorkspaceSignal::FavoritesChanged(UserId(Uuid::from_u128(n)))
}

/// What a commit in workspace `id` with that signal announces.
fn marked(id: WorkspaceId, n: u128) -> Committed {
    Committed::Workspace {
        id,
        signals: vec![mark(n)],
    }
}

async fn next(signals: &mut broadcast::Receiver<Arc<Committed>>) -> Result<Committed> {
    let committed = timeout(PATIENCE, signals.recv())
        .await
        .context("nothing was announced")??;
    Ok((*committed).clone())
}

fn code(error: &DbError) -> Option<ApiErrorCode> {
    match error {
        DbError::Refused(refusal) => Some(refusal.code),
        DbError::Constraint { .. } | DbError::Unavailable(_) | DbError::Internal(_) => None,
    }
}

async fn set_role(db: &Db, actor: &Actor, role: &str) -> Result<()> {
    sqlx::query("UPDATE memberships SET role = $2 WHERE user_id = $1")
        .bind(actor.id.0)
        .bind(role)
        .execute(&db.pool)
        .await?;
    Ok(())
}

async fn workspace_name(db: &Db, id: WorkspaceId) -> Result<String> {
    Ok(
        sqlx::query_scalar("SELECT name FROM workspaces WHERE id = $1")
            .bind(id.0)
            .fetch_one(&db.pool)
            .await?,
    )
}

async fn rename(tx: &mut WorkspaceTx, name: &str) -> Result<()> {
    let id = tx.scope().workspace_id();
    sqlx::query("UPDATE workspaces SET name = $2 WHERE id = $1")
        .bind(id.0)
        .bind(name)
        .execute(tx.conn())
        .await?;
    Ok(())
}

#[tokio::test]
async fn someone_who_was_removed_cannot_write() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    sqlx::query("DELETE FROM memberships WHERE user_id = $1")
        .bind(world.a.member.id.0)
        .execute(test_db.pool())
        .await?;
    let refused = db.write_in(&member).await.err().context("it was let in")?;
    assert_eq!(code(&refused), Some(ApiErrorCode::NotFound));

    let elsewhere = db.write_as_invitee(WorkspaceId::generate()).await.err();
    let elsewhere = elsewhere.context("there is no such workspace")?;
    assert_eq!(elsewhere.to_string(), refused.to_string());
    test_db.close().await
}

#[tokio::test]
async fn the_role_is_the_one_after_the_wait_for_the_lock() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;

    let first = db.write_in(&owner).await?;
    let mut waiting = JoinSet::new();
    waiting.spawn({
        let db = db.clone();
        async move { db.write_in(&admin).await.map(|tx| tx.scope().shown_role()) }
    });
    tokio::time::sleep(A_MOMENT).await;
    assert!(waiting.try_join_next().is_none(), "it did not wait");
    set_role(&db, &world.a.admin, "guest").await?;
    first.commit().await?;
    let role = waiting.join_next().await.context("no task")??;
    assert_eq!(role?, WorkspaceRole::Guest);
    test_db.close().await
}

#[tokio::test]
async fn a_second_writer_sees_what_the_first_stored() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;

    let mut first = db.write_in(&owner).await?;
    let mut second = JoinSet::new();
    second.spawn({
        let (db, owner) = (db.clone(), owner.clone());
        async move {
            let mut tx = db.write_in(&owner).await?;
            let count: i64 = sqlx::query_scalar("SELECT count(*) FROM groups WHERE name = 'New'")
                .fetch_one(tx.conn())
                .await?;
            anyhow::Ok(count)
        }
    });
    tokio::time::sleep(A_MOMENT).await;
    sqlx::query("INSERT INTO groups (workspace_id, id, name) VALUES ($1, uuidv7(), 'New')")
        .bind(world.a.id.0)
        .execute(first.conn())
        .await?;
    first.commit().await?;
    assert_eq!(second.join_next().await.context("no task")???, 1);

    // Another workspace never waits.
    let held = db.write_in(&owner).await?;
    let other = scope(&db, &world.b.owner, world.b.id).await?;
    timeout(PATIENCE, db.write_in(&other)).await??;
    drop(held);
    test_db.close().await
}

#[tokio::test]
async fn a_change_is_visible_once_it_is_announced_and_silent_when_undone() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let mut signals = db.signals();

    let mut undone = db.write_in(&owner).await?;
    undone.signal(mark(1));
    drop(undone);

    let mut tx = db.write_in(&owner).await?;
    rename(&mut tx, "Visible").await?;
    tx.signal(WorkspaceSignal::WorkspaceChanged);
    let mut commits = JoinSet::new();
    commits.spawn(tx.commit());
    let committed = timeout(PATIENCE, signals.recv()).await??;
    assert_eq!(workspace_name(&db, world.a.id).await?, "Visible");
    let changed = Committed::Workspace {
        id: world.a.id,
        signals: vec![WorkspaceSignal::WorkspaceChanged],
    };
    assert_eq!(*committed, changed, "not mark(1)");
    commits.join_next().await.context("no task")???;

    // Nothing to say: nothing is sent.
    db.write_in(&owner).await?.commit().await?;
    assert!(signals.try_recv().is_err());
    test_db.close().await
}

#[tokio::test]
async fn a_commit_that_postgres_refuses_is_silent() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    on_commit(&test_db, Trigger::Fail).await?;
    let mut signals = db.signals();
    let mut tx = db.write_in(&owner).await?;
    rename(&mut tx, "Refused").await?;
    tx.signal(mark(1));
    let refused = tx.commit().await;
    assert!(matches!(refused, Err(DbError::Internal(_))), "{refused:?}");
    assert!(signals.try_recv().is_err());
    test_db.close().await
}

/// What a disconnected client does to its handler: the future is dropped while it waits.
#[tokio::test]
async fn a_commit_that_has_started_is_announced_even_if_the_caller_goes_away() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let mut signals = db.signals();
    let mut tx = db.write_in(&owner).await?;
    rename(&mut tx, "Kept").await?;
    tx.signal(mark(1));

    // Holds the turn, so the commit has started and cannot finish.
    let turn = db.hub.turn(&marked(world.a.id, 0)).await;
    let (started, has_started) = oneshot::channel();
    let mut caller = JoinSet::new();
    caller.spawn(async move {
        let mut commit = Box::pin(tx.commit());
        // Polls the commit once.
        let first = futures_poll_once(&mut commit).await;
        let _ = started.send(first);
        commit.await
    });
    assert!(!has_started.await?, "it finished without its turn");
    caller.shutdown().await;
    // Until it has its turn it is neither announced nor stored: whoever holds the turn may have
    // committed before it and not be announced yet.
    tokio::time::sleep(A_MOMENT).await;
    assert!(signals.try_recv().is_err());
    assert_eq!(workspace_name(&db, world.a.id).await?, "Workspace a");
    drop(turn);

    assert_eq!(next(&mut signals).await?, marked(world.a.id, 1));
    assert_eq!(workspace_name(&db, world.a.id).await?, "Kept");
    test_db.close().await
}

/// Polls `future` once and says whether it is finished.
async fn futures_poll_once<F: Future + Unpin>(future: &mut F) -> bool {
    std::future::poll_fn(|cx| {
        std::task::Poll::Ready(std::pin::Pin::new(&mut *future).poll(cx).is_ready())
    })
    .await
}

#[tokio::test]
async fn commits_of_one_workspace_are_announced_in_order() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    sqlx::query("CREATE TABLE written (at BIGSERIAL, n BIGINT)")
        .execute(test_db.pool())
        .await?;
    let mut signals = db.signals();
    let mut writers = JoinSet::new();
    for n in 0..50_u32 {
        let (db, owner) = (db.clone(), owner.clone());
        writers.spawn(async move {
            let mut tx = db.write_in(&owner).await?;
            sqlx::query("INSERT INTO written (n) VALUES ($1)")
                .bind(i64::from(n))
                .execute(tx.conn())
                .await?;
            tx.signal(mark(u128::from(n)));
            anyhow::Ok(tx.commit().await?)
        });
    }
    while let Some(done) = writers.join_next().await {
        done??;
    }
    let order: Vec<i64> = sqlx::query_scalar("SELECT n FROM written ORDER BY at")
        .fetch_all(test_db.pool())
        .await?;
    assert_eq!(order.len(), 50);
    for n in order {
        assert_eq!(
            next(&mut signals).await?,
            marked(world.a.id, u128::try_from(n)?)
        );
    }
    test_db.close().await
}

/// What happens at `COMMIT` of a transaction that renamed a workspace.
enum Trigger {
    Fail,
    /// For 4 seconds, longer than [`COMMIT_LIMIT`] in tests.
    Stall,
}

/// Adds a deferred trigger, which runs inside `COMMIT`.
async fn on_commit(db: &TestDb, what: Trigger) -> Result<()> {
    let function = match what {
        Trigger::Fail => {
            "CREATE FUNCTION on_commit() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN RAISE EXCEPTION 'refused'; END $$"
        }
        Trigger::Stall => {
            "CREATE FUNCTION on_commit() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN PERFORM pg_sleep(4); RETURN NULL; END $$"
        }
    };
    let trigger = "CREATE CONSTRAINT TRIGGER slow AFTER UPDATE OF name ON workspaces
                   DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION on_commit()";
    for sql in [function, trigger] {
        sqlx::query(sql).execute(db.pool()).await?;
    }
    Ok(())
}

/// Renames workspace A in a transaction whose commit stalls.
async fn stalling_commit(test_db: &TestDb, db: &Db, owner: &Scope) -> Result<WorkspaceTx> {
    on_commit(test_db, Trigger::Stall).await?;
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
    assert!(matches!(answer, Err(DbError::Unavailable(_))), "{answer:?}");
    assert_eq!(*signals.try_recv()?, Committed::Resync);
    assert_eq!(workspace_name(&db, world.a.id).await?, "Workspace a");

    // The turn is free again, and other workspaces go on.
    timeout(A_MOMENT, db.hub.turn(&marked(world.a.id, 0))).await?;
    let mut elsewhere = db.write_in(&other).await?;
    elsewhere.signal(mark(2));
    elsewhere.commit().await?;
    assert_eq!(next(&mut signals).await?, marked(world.b.id, 2));

    assert_eq!(next(&mut signals).await?, Committed::Resync);
    assert_eq!(workspace_name(&db, world.a.id).await?, "Stalled");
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
    tokio::time::sleep(A_MOMENT).await;
    sqlx::query("SELECT pg_terminate_backend($1)")
        .bind(backend)
        .execute(test_db.pool())
        .await?;
    let answer = commits.join_next().await.context("no task")??;
    assert!(matches!(answer, Err(DbError::Unavailable(_))), "{answer:?}");
    assert_eq!(next(&mut signals).await?, Committed::Resync);
    assert_eq!(next(&mut signals).await?, Committed::Resync);
    // The workspace can be written again by the time of the second one.
    timeout(PATIENCE, db.write_in(&owner)).await??;
    test_db.close().await
}

#[tokio::test]
async fn closing_waits_for_a_running_commit() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let mut tx = db.write_in(&owner).await?;
    tx.signal(mark(1));
    let turn = db.hub.turn(&marked(world.a.id, 0)).await;
    let mut signals = db.signals();
    let mut commits = JoinSet::new();
    commits.spawn(tx.commit());
    let mut closing = JoinSet::new();
    closing.spawn({
        let db = db.clone();
        async move { db.close().await }
    });
    tokio::time::sleep(A_MOMENT).await;
    assert!(!db.pool.is_closed(), "it did not wait");
    drop(turn);
    closing.join_next().await.context("no task")??;
    assert_eq!(next(&mut signals).await?, marked(world.a.id, 1));
    assert!(db.pool.is_closed());
    test_db.close().await
}

/// Locks workspace `first`, waits until the other task has locked its own, then locks `second`.
async fn cross(
    db: &Db,
    first: WorkspaceId,
    second: WorkspaceId,
    tries: &AtomicU32,
) -> Result<(), DbError> {
    let mut tx = db.write().await?;
    let both = if tries.fetch_add(1, Ordering::SeqCst) < 2 {
        [Some(first), Some(second)]
    } else {
        [Some(first), None]
    };
    for id in both.into_iter().flatten() {
        sqlx::query("SELECT 1 FROM workspaces WHERE id = $1 FOR NO KEY UPDATE")
            .bind(id.0)
            .execute(tx.conn())
            .await?;
        tokio::time::sleep(A_MOMENT).await;
    }
    tx.commit().await
}

#[tokio::test]
async fn a_deadlock_is_tried_again() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let tries = AtomicU32::new(0);
    let (a, b) = (world.a.id, world.b.id);
    let (one, two) = tokio::join!(
        retry(|| cross(&db, a, b, &tries)),
        retry(|| cross(&db, b, a, &tries)),
    );
    one?;
    two?;
    assert_eq!(
        tries.load(Ordering::SeqCst),
        3,
        "one of two was tried again"
    );
    test_db.close().await
}

#[tokio::test]
async fn only_what_postgres_undid_is_tried_again() -> Result<()> {
    let test_db = TestDb::new().await?;
    let db = Db::from_pool(test_db.pool().clone());
    let deadlocks = AtomicU32::new(0);
    let gave_up: Result<(), DbError> = retry(|| async {
        deadlocks.fetch_add(1, Ordering::SeqCst);
        sqlx::query("DO $$ BEGIN RAISE EXCEPTION 'x' USING ERRCODE = '40P01'; END $$")
            .execute(&db.pool)
            .await?;
        Ok(())
    })
    .await;
    assert!(
        matches!(gave_up, Err(DbError::Unavailable(_))),
        "{gave_up:?}"
    );
    assert_eq!(deadlocks.load(Ordering::SeqCst), 3);

    let refusals = AtomicU32::new(0);
    let refused: Result<(), DbError> = retry(|| async {
        refusals.fetch_add(1, Ordering::SeqCst);
        Err(Refusal::ROLE_TOO_LOW.into())
    })
    .await;
    let Err(refused) = refused else {
        bail!("it was not refused");
    };
    assert_eq!(code(&refused), Some(ApiErrorCode::Forbidden));
    assert_eq!(refusals.load(Ordering::SeqCst), 1);
    test_db.close().await
}

#[tokio::test]
async fn joining_is_logged_in_the_name_of_who_joined_and_announced() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let mut signals = db.signals();
    let new = world.outsider.id;
    let tx = db.write_as_invitee(world.a.id).await?;
    let tx = tx.join(new, WorkspaceRole::Guest).await?;
    assert_eq!(
        (tx.scope().user_id(), tx.scope().shown_role()),
        (new, WorkspaceRole::Guest)
    );
    tx.commit().await?;
    let joined = Committed::Workspace {
        id: world.a.id,
        signals: vec![
            WorkspaceSignal::MembersChanged,
            WorkspaceSignal::AccessChanged,
        ],
    };
    assert_eq!(next(&mut signals).await?, joined);
    let log = test_db
        .texts(
            "SELECT action || ' ' || detail FROM audit_log
              WHERE actor_id = $1::uuid AND subject_id = $1::uuid",
            &[&new.0.to_string()],
        )
        .await?;
    assert_eq!(log, [Some("member_joined guest".to_owned())]);
    scope(&db, &world.outsider, world.a.id).await?;

    // Joining again neither fails as a bug nor changes the role.
    let tx = db.write_as_invitee(world.a.id).await?;
    let again = tx.join(new, WorkspaceRole::Admin).await.err();
    let again = again.context("joined twice")?;
    assert_eq!(code(&again), Some(ApiErrorCode::Conflict));
    let still = scope(&db, &world.outsider, world.a.id).await?;
    assert_eq!(still.shown_role(), WorkspaceRole::Guest);
    test_db.close().await
}

#[tokio::test]
async fn a_new_workspace_does_not_swallow_signals_of_accounts() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let mut tx = db.write().await?;
    tx.signal(AccountSignal::UserDisabled(world.outsider.id));
    let name = WorkspaceName::try_from("Work".to_owned())?;
    let slug = WorkspaceSlug::from_name("Work");
    let refused = tx.new_workspace(&name, &slug, world.outsider.id).await;
    assert!(matches!(refused, Err(DbError::Internal(_))), "{refused:?}");
    test_db.close().await
}
