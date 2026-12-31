//! A lock that is lost, taken back, or with somebody else, and what its holder alone may do. The database is the
//! same for every server on it, so each of these starts its own.

use anyhow::{Context as _, Result};
use sqlx::Postgres;
use sqlx::pool::PoolConnection;
use zettel_test_support::{Proxy, TestDb, until_equal};

use super::*;
use crate::body::{Started, start};

/// For somebody who is not going to get the lock.
pub(in crate::body) const SHORT: Patience = Patience {
    reach: Duration::from_secs(5),
    limit: Duration::from_millis(400),
    say: Duration::from_millis(100),
    ask: Duration::from_millis(50),
};

/// Ends the sessions that hold the lock, without telling anybody.
pub(in crate::body) async fn end_the_lock(db: &TestDb) -> Result<()> {
    let ended = db
        .run(
            "SELECT pg_terminate_backend(l.pid, 5000) FROM pg_locks l JOIN pg_database d ON d.oid = l.database
              WHERE l.locktype = 'advisory' AND l.granted AND d.datname = current_database()",
            &[],
        )
        .await?;
    assert_eq!(ended, 1, "one server has it");
    Ok(())
}

/// Asks until the database answers. On a busy machine that can take longer than one try waits.
pub(in crate::body) async fn take_back(
    lock: &mut ServerLock,
    writer: &Writer,
) -> Result<TakenBack> {
    let mut error = None;
    for _ in 0..10 {
        match lock.take_back(writer).await {
            Ok(taken) => return Ok(taken),
            Err(late) => error = Some(late),
        }
    }
    Err(error.context("it was not asked")?.into())
}

/// A session that has the lock, as a server has for as long as it runs, and has done nothing else.
pub(in crate::body) struct AsAServer(PoolConnection<Postgres>);

impl AsAServer {
    pub(in crate::body) async fn on(db: &TestDb) -> Result<Self> {
        let mut conn = db.pool().acquire().await?;
        anyhow::ensure!(try_lock(&mut conn).await?, "somebody else has the lock");
        Ok(Self(conn))
    }

    /// Which session of Postgres it is.
    pub(in crate::body) async fn session(&mut self) -> Result<String> {
        let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
            .fetch_one(&mut *self.0)
            .await?;
        Ok(pid.to_string())
    }

    /// As a server that stops.
    pub(in crate::body) async fn stop(mut self) -> Result<()> {
        sqlx::query("SELECT pg_advisory_unlock_all()")
            .execute(&mut *self.0)
            .await?;
        Ok(())
    }
}

#[tokio::test]
async fn a_lock_whose_connection_broke_is_taken_back() -> Result<()> {
    let test_db = TestDb::new().await?;
    let Started {
        db,
        mut lock,
        writer,
    } = start(&test_db.url()).await?;
    lock.check().await?;
    end_the_lock(&test_db).await?;
    assert!(matches!(lock.check().await, Err(DbError::Unavailable(_))));
    assert_eq!(take_back(&mut lock, &writer).await?, TakenBack::Yes);
    lock.check().await?;
    let refused = crate::body::writer::start_with(&test_db.url(), SHORT).await;
    assert!(refused.is_err(), "nobody has the lock");
    db.close().await;
    test_db.close().await
}

/// As when a new server has just started and has not stored its epoch yet, or an old one is about to stop.
#[tokio::test]
async fn a_lock_that_somebody_else_has_is_not_held() -> Result<()> {
    let test_db = TestDb::new().await?;
    let Started {
        db,
        mut lock,
        writer,
    } = start(&test_db.url()).await?;
    end_the_lock(&test_db).await?;
    let other = AsAServer::on(&test_db).await?;
    assert_eq!(take_back(&mut lock, &writer).await?, TakenBack::Held);
    // This connection is alive, and that says nothing.
    assert!(matches!(lock.check().await, Err(DbError::Unavailable(_))));
    other.stop().await?;
    assert_eq!(take_back(&mut lock, &writer).await?, TakenBack::Yes);
    db.close().await;
    test_db.close().await
}

/// Whoever has the value has had the lock. Once it is with somebody else, the tables stay as they are.
#[tokio::test]
async fn nobody_changes_the_tables_with_a_lock_that_somebody_else_has_by_now() -> Result<()> {
    let test_db = TestDb::new().await?;
    let Started {
        db,
        mut lock,
        writer,
    } = start(&test_db.url()).await?;
    end_the_lock(&test_db).await?;
    let other = AsAServer::on(&test_db).await?;
    assert_eq!(take_back(&mut lock, &writer).await?, TakenBack::Held);
    let refused = lock.migrate().await.err().context("it went on")?;
    let refused = format!("{refused:#}");
    assert!(refused.contains("is not held any more"), "{refused}");
    other.stop().await?;
    // It asks, and has the lock again.
    lock.migrate().await?;
    lock.check().await?;
    db.close().await;
    test_db.close().await
}

#[tokio::test]
async fn a_server_that_was_replaced_hears_so_whoever_has_the_lock() -> Result<()> {
    let test_db = TestDb::new().await?;
    let Started {
        db,
        mut lock,
        writer,
    } = start(&test_db.url()).await?;
    end_the_lock(&test_db).await?;
    let new = start(&test_db.url()).await?;
    assert_eq!(take_back(&mut lock, &writer).await?, TakenBack::Replaced);
    new.db.close().await;
    drop(new.lock);
    assert_eq!(take_back(&mut lock, &writer).await?, TakenBack::Replaced);
    db.close().await;
    test_db.close().await
}

/// After a failover the old connection can lead to the server that was replaced, which answers and gives out locks, and
/// so can a new one for a while.
#[tokio::test]
async fn a_lock_on_a_server_that_takes_no_changes_is_none() -> Result<()> {
    let test_db = TestDb::new().await?;
    let Started {
        db,
        mut lock,
        writer,
    } = start(&test_db.url()).await?;
    let replaced = "DO $$ BEGIN EXECUTE format(
        'ALTER DATABASE %I SET default_transaction_read_only = on', current_database()); END $$";
    test_db.run(replaced, &[]).await?;
    sqlx::query("SET default_transaction_read_only = on")
        .execute(lock.conn())
        .await?;
    assert!(matches!(lock.check().await, Err(DbError::Unavailable(_))));
    let still = lock.take_back(&writer).await;
    assert!(matches!(still, Err(DbError::Unavailable(_))), "{still:?}");
    // The address leads to the one that has taken its place.
    let found = "DO $$ BEGIN EXECUTE format(
        'ALTER DATABASE %I RESET default_transaction_read_only', current_database()); END $$";
    test_db.run(found, &[]).await?;
    until_equal("it is taken back", &TakenBack::Yes, async || {
        take_back(&mut lock, &writer).await
    })
    .await?;
    lock.check().await?;
    db.close().await;
    test_db.close().await
}

/// The network fails for a while without closing anything. Postgres still counts the old connection, and
/// gives the lock to nobody else, not even to this server.
#[tokio::test]
async fn a_lock_behind_a_silent_connection_is_missed_and_not_given_away() -> Result<()> {
    let test_db = TestDb::new().await?;
    let proxy = Proxy::start(&test_db).await?;
    let Started {
        db,
        mut lock,
        writer,
    } = start(&proxy.url()).await?;
    proxy.silence();
    assert!(matches!(lock.check().await, Err(DbError::Unavailable(_))));
    let taken = take_back(&mut lock, &writer).await?;
    assert_ne!(taken, TakenBack::Replaced);
    // By now Postgres has heard that the old connection is closed.
    if taken != TakenBack::Yes {
        until_equal("it is taken back", &TakenBack::Yes, async || {
            take_back(&mut lock, &writer).await
        })
        .await?;
    }
    db.close().await;
    test_db.close().await
}

/// Or a server whose machine has lost its power would keep the next one from starting for two hours. And after
/// a crash of Postgres the server that was replaced would be the one that may write.
#[tokio::test]
async fn the_connection_of_the_lock_has_its_settings() -> Result<()> {
    let test_db = TestDb::new().await?;
    let mut started = start(&test_db.url()).await?;
    for (name, wanted) in [
        ("tcp_keepalives_idle", "5"),
        ("tcp_keepalives_interval", "5"),
        ("tcp_keepalives_count", "3"),
        ("tcp_user_timeout", "20000"),
        ("synchronous_commit", "on"),
    ] {
        let set: String = sqlx::query_scalar("SELECT setting FROM pg_settings WHERE name = $1")
            .bind(name)
            .fetch_one(started.lock.conn())
            .await?;
        assert_eq!(set, wanted, "{name}");
    }
    let shown = format!("{started:?}");
    assert!(
        !shown.contains("tcp_keepalives"),
        "the options have the password: {shown}"
    );
    started.db.close().await;
    test_db.close().await
}
