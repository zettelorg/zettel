//! These are here and not in `tests/` because they open transactions, which nothing outside this
//! crate can do.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use tokio::sync::{Barrier, broadcast, oneshot};
use tokio::task::JoinSet;
use tokio::time::timeout;
use uuid::Uuid;
use zettel_api::{ApiErrorCode, UserId, WorkspaceId, WorkspaceRole};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, World};

use super::*;
use crate::{ClientInfo, SecretHash, SessionSecret};

/// Long enough for a statement to reach a lock and wait for it.
pub(crate) const A_MOMENT: Duration = Duration::from_millis(150);
pub(super) const PATIENCE: Duration = Duration::from_secs(10);

pub(crate) async fn world() -> Result<(TestDb, World, Db)> {
    let test_db = TestDb::new().await?;
    let world = World::create(&test_db).await?;
    let db = Db::from_pool(test_db.pool().clone());
    Ok((test_db, world, db))
}

pub(crate) async fn scope(db: &Db, actor: &Actor, workspace: WorkspaceId) -> Result<Scope> {
    let secret = SessionSecret::parse(&actor.session_token).context("not a secret")?;
    let session = db
        .principal_by_session(&SecretHash::of(&secret), ClientInfo::default())
        .await?
        .context("not signed in")?;
    Ok(db.enter(&session.into(), workspace).await?)
}

/// A signal that tells commits apart in these tests.
pub(super) fn mark(n: u128) -> WorkspaceSignal {
    WorkspaceSignal::FavoritesChanged(UserId(Uuid::from_u128(n)))
}

/// What a commit in workspace `id` with that signal announces.
pub(super) fn marked(id: WorkspaceId, n: u128) -> Committed {
    Committed::Workspace {
        id,
        signals: vec![mark(n)],
    }
}

pub(super) async fn next(signals: &mut broadcast::Receiver<Arc<Committed>>) -> Result<Committed> {
    let committed = timeout(PATIENCE, signals.recv())
        .await
        .context("nothing was announced")??;
    Ok((*committed).clone())
}

pub(crate) fn code(error: &DbError) -> Option<ApiErrorCode> {
    match error {
        DbError::Refused(refusal) => Some(refusal.code),
        DbError::Constraint { .. }
        | DbError::Unavailable(_)
        | DbError::OutcomeUnknown(_)
        | DbError::Internal(_) => None,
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

pub(super) async fn workspace_name(db: &Db, id: WorkspaceId) -> Result<String> {
    Ok(
        sqlx::query_scalar("SELECT name FROM workspaces WHERE id = $1")
            .bind(id.0)
            .fetch_one(&db.pool)
            .await?,
    )
}

pub(super) async fn rename(tx: &mut WorkspaceTx, name: &str) -> Result<()> {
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

/// A caller that ignores the error of a statement and carries on. Postgres undoes the transaction at
/// `COMMIT` without calling that an error.
#[tokio::test]
async fn a_commit_after_a_failed_statement_is_an_error_and_silent() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let mut signals = db.signals();
    let mut tx = db.write_in(&owner).await?;
    rename(&mut tx, "Lost").await?;
    let ignored = sqlx::query("SELECT nothing").execute(tx.conn()).await;
    assert!(ignored.is_err());
    tx.signal(mark(1));
    let outcome = tx.commit().await;
    assert!(matches!(outcome, Err(DbError::Internal(_))), "{outcome:?}");
    assert!(
        signals.try_recv().is_err(),
        "it announced what never happened"
    );
    assert_eq!(workspace_name(&db, world.a.id).await?, "Workspace a");
    test_db.close().await
}

/// The pool has 4 connections, and 20 writers wait for one workspace.
#[tokio::test]
async fn a_blocked_workspace_leaves_the_connections_to_the_others() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let first = db.write_in(&owner).await?;
    let mut waiting = JoinSet::new();
    for _ in 0..20 {
        let (db, owner) = (db.clone(), owner.clone());
        waiting.spawn(async move { db.write_in(&owner).await?.commit().await });
    }
    tokio::time::sleep(A_MOMENT).await;
    assert!(waiting.try_join_next().is_none(), "they did not wait");
    let elsewhere = async {
        let other = scope(&db, &world.b.owner, world.b.id).await?;
        db.write_in(&other).await?.commit().await?;
        anyhow::Ok(())
    };
    timeout(Duration::from_secs(1), elsewhere).await??;
    first.commit().await?;
    while let Some(done) = waiting.join_next().await {
        done??;
    }
    test_db.close().await
}

/// What a disconnected client does to its handler: the future is dropped while it waits.
#[tokio::test]
async fn a_commit_that_has_started_is_announced_even_if_the_caller_goes_away() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let mut signals = db.signals();
    on_commit(&test_db, Trigger::Slow).await?;
    let mut tx = db.write_in(&owner).await?;
    rename(&mut tx, "Kept").await?;
    tx.signal(mark(1));
    let (started, has_started) = oneshot::channel();
    let mut caller = JoinSet::new();
    caller.spawn(async move {
        let mut commit = Box::pin(tx.commit());
        // Polls the commit once.
        let first = futures_poll_once(&mut commit).await;
        let _ = started.send(first);
        commit.await
    });
    assert!(!has_started.await?, "it is over already");
    caller.shutdown().await;
    assert!(signals.try_recv().is_err());
    assert_eq!(workspace_name(&db, world.a.id).await?, "Workspace a");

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
pub(super) enum Trigger {
    Fail,
    /// For half a second.
    Slow,
    /// For 4 seconds, longer than [`COMMIT_LIMIT`] in tests.
    Stall,
}

/// Adds a deferred trigger, which runs inside `COMMIT`.
pub(super) async fn on_commit(db: &TestDb, what: Trigger) -> Result<()> {
    let function = match what {
        Trigger::Fail => {
            "CREATE FUNCTION on_commit() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN RAISE EXCEPTION 'refused'; END $$"
        }
        Trigger::Slow => {
            "CREATE FUNCTION on_commit() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN PERFORM pg_sleep(0.5); RETURN NULL; END $$"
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

#[tokio::test]
async fn closing_waits_for_a_running_commit() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    on_commit(&test_db, Trigger::Slow).await?;
    let mut tx = db.write_in(&owner).await?;
    rename(&mut tx, "Slow").await?;
    tx.signal(mark(1));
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
    closing.join_next().await.context("no task")??;
    assert_eq!(next(&mut signals).await?, marked(world.a.id, 1));
    assert!(db.pool.is_closed());
    test_db.close().await
}

async fn lock(tx: &mut WriteTx, id: WorkspaceId) -> Result<(), DbError> {
    sqlx::query("SELECT 1 FROM workspaces WHERE id = $1 FOR NO KEY UPDATE")
        .bind(id.0)
        .execute(tx.conn())
        .await?;
    Ok(())
}

/// Locks workspace `first`. The first two times it then waits until the other task has locked its own,
/// and asks for `second`, which cannot end well for both.
async fn cross(
    db: &Db,
    first: WorkspaceId,
    second: WorkspaceId,
    tries: &AtomicU32,
    both_hold_one: &Barrier,
) -> Result<(), DbError> {
    let mut tx = db.write().await?;
    lock(&mut tx, first).await?;
    if tries.fetch_add(1, Ordering::SeqCst) < 2 {
        both_hold_one.wait().await;
        lock(&mut tx, second).await?;
    }
    tx.commit().await
}

#[tokio::test]
async fn a_deadlock_is_tried_again() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let tries = AtomicU32::new(0);
    let both_hold_one = Barrier::new(2);
    let (a, b) = (world.a.id, world.b.id);
    let (one, two) = tokio::join!(
        retry(|| cross(&db, a, b, &tries, &both_hold_one)),
        retry(|| cross(&db, b, a, &tries, &both_hold_one)),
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
        deadlock(db.write().await?.conn()).await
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

/// Fails as Postgres does when it undoes a transaction to resolve a deadlock.
async fn deadlock(conn: &mut sqlx::PgConnection) -> Result<(), DbError> {
    sqlx::query("DO $$ BEGIN RAISE EXCEPTION 'x' USING ERRCODE = '40P01'; END $$")
        .execute(conn)
        .await?;
    Ok(())
}

/// So the attempts together have as long as one: what `Open::check` measures does not begin anew.
#[tokio::test]
async fn every_attempt_counts_from_the_first_one() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let began = std::sync::Mutex::new(Vec::new());
    let gave_up: Result<(), DbError> = retry(|| async {
        // A write in a workspace waits for its turn before it opens anything, and the others do not.
        let mut tx = db.write_in(&owner).await?;
        began.lock().unwrap().push(tx.locked.open.began);
        deadlock(tx.conn()).await?;
        tx.commit().await
    })
    .await;
    assert!(gave_up.is_err_and(|error| error.is_retryable()));
    let elsewhere: Result<Instant, DbError> = retry(|| async {
        let tx = db.write().await?;
        Ok(tx.open.began)
    })
    .await;
    let began = began.into_inner()?;
    assert_eq!(began.len(), 3);
    assert_eq!(began, [began[0]; 3]);
    // The next write has a clock of its own, whoever makes it.
    assert!(elsewhere? > began[0]);
    test_db.close().await
}

/// Whoever waits for a write is gone after `WRITE_LIMIT`, and must have its answer by then.
#[tokio::test]
async fn nothing_is_tried_again_when_there_is_too_little_time_for_it() -> Result<()> {
    let test_db = TestDb::new().await?;
    let db = Db::from_pool(test_db.pool().clone());
    let plenty = LEAST_FOR_ANOTHER + Duration::from_secs(60);
    for (limit, attempts) in [(LEAST_FOR_ANOTHER, 1), (plenty, 3)] {
        let tries = AtomicU32::new(0);
        let gave_up: Result<(), DbError> = retry_within(limit, || async {
            tries.fetch_add(1, Ordering::SeqCst);
            deadlock(db.write().await?.conn()).await
        })
        .await;
        // What Postgres said, so that whoever asked may try it again.
        assert!(gave_up.is_err_and(|error| error.is_retryable()));
        assert_eq!(tries.load(Ordering::SeqCst), attempts, "{limit:?}");
    }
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
            WorkspaceSignal::AccessChanged(Readers::People(vec![new])),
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
