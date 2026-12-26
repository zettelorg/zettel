//! Commits whose outcome is not known: one that takes too long, one whose connection breaks, and one
//! whose connection goes silent.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{Context as _, Result};
use sqlx::postgres::PgConnectOptions;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;
use tokio::time::timeout;
use zettel_test_support::TestDb;

use super::tests::{
    A_MOMENT, PATIENCE, Trigger, mark, marked, next, on_commit, rename, scope, workspace_name,
    world,
};
use super::*;
use crate::connect::connect;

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
    tokio::time::sleep(A_MOMENT).await;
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
    on_commit(&test_db, Trigger::Stall).await?;
    sqlx::query(
        "CREATE CONSTRAINT TRIGGER slow_insert AFTER INSERT ON workspaces
         DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION on_commit()",
    )
    .execute(test_db.pool())
    .await?;
    let name = WorkspaceName::try_from("Work".to_owned())?;
    let slug = WorkspaceSlug::from_name("Work");
    let creator = world.instance_admin.id;
    let tx = db
        .write(Unnamed::Machine)
        .await?
        .new_workspace(&name, &slug, creator);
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
    assert_eq!(next(&mut signals).await?, Committed::Resync);
    assert_eq!(workspace_name(&db, id).await?, "Work");
    test_db.close().await
}

/// Forwards connections to Postgres, and can stop passing on what Postgres says: like a network
/// that fails without closing anything.
struct Proxy {
    address: SocketAddr,
    /// One per connection made so far.
    silent: Arc<Mutex<Vec<Arc<AtomicBool>>>>,
    _tasks: JoinSet<()>,
}

impl Proxy {
    async fn start(server: SocketAddr) -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let silent = Arc::<Mutex<Vec<Arc<AtomicBool>>>>::default();
        let mut tasks = JoinSet::new();
        tasks.spawn({
            let silent = Arc::clone(&silent);
            async move {
                let mut connections = JoinSet::new();
                while let Ok((client, _)) = listener.accept().await {
                    let muted = Arc::new(AtomicBool::new(false));
                    silent.lock().unwrap().push(Arc::clone(&muted));
                    connections.spawn(forward(client, server, muted));
                }
            }
        });
        Ok(Self {
            address,
            silent,
            _tasks: tasks,
        })
    }

    /// Silences every connection there is. New ones work.
    fn silence(&self) {
        for muted in self.silent.lock().unwrap().iter() {
            muted.store(true, Ordering::SeqCst);
        }
    }
}

async fn forward(client: TcpStream, server: SocketAddr, muted: Arc<AtomicBool>) {
    let Ok(server) = TcpStream::connect(server).await else {
        return;
    };
    let (mut from_client, mut to_client) = client.into_split();
    let (mut from_server, mut to_server) = server.into_split();
    let up = tokio::io::copy(&mut from_client, &mut to_server);
    let down = async {
        let mut buffer = [0; 4096];
        while let Ok(read @ 1..) = from_server.read(&mut buffer).await {
            let passes = !muted.load(Ordering::SeqCst);
            if passes && to_client.write_all(&buffer[..read]).await.is_err() {
                return;
            }
        }
    };
    let _ = tokio::join!(up, down);
}

#[tokio::test]
async fn a_connection_that_goes_silent_resyncs_twice_and_is_closed() -> Result<()> {
    let (test_db, world, _) = world().await?;
    let options = test_db.pool().connect_options();
    let server = tokio::net::lookup_host((options.get_host(), options.get_port()))
        .await?
        .next()
        .context("no address")?;
    let proxy = Proxy::start(server).await?;
    let through = PgConnectOptions::clone(&options)
        .host(&proxy.address.ip().to_string())
        .port(proxy.address.port());
    let db = Db::from_pool(connect(through, 2).await?);
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let mut signals = db.signals();
    on_commit(&test_db, Trigger::Slow).await?;
    let mut tx = db.write_in(&owner).await?;
    rename(&mut tx, "Landed").await?;
    let mut commits = JoinSet::new();
    commits.spawn(tx.commit());
    tokio::time::sleep(A_MOMENT).await;
    proxy.silence();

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
