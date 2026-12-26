//! Two servers on one database, and one that loses its lock. The database is the same for all of them, so
//! each of these starts its own servers.

use std::pin::pin;

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use tokio::time::timeout;
use zettel_test_support::fixtures::{BodyWorld, PageWorld, World};
use zettel_test_support::{Proxy, TestDb};

use super::*;

const A_MOMENT: Duration = Duration::from_millis(300);

/// For somebody who is not going to get the lock.
const SHORT: Patience = Patience {
    limit: Duration::from_millis(400),
    say: Duration::from_millis(100),
    ask: Duration::from_millis(50),
};

/// Ends the sessions that hold the lock, without telling anybody.
async fn end_the_lock(db: &TestDb) -> Result<()> {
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
async fn take_back(lock: &mut ServerLock, writer: &Writer) -> Result<TakenBack> {
    let mut error = None;
    for _ in 0..10 {
        match lock.take_back(writer).await {
            Ok(taken) => return Ok(taken),
            Err(late) => error = Some(late),
        }
    }
    Err(error.context("it was not asked")?.into())
}

async fn may_write(started: &Started, writer: &Writer) -> Result<(), DbError> {
    let mut tx = started.db.body_pool.begin().await?;
    writer.hold(&mut tx).await
}

fn is_fenced<T>(result: &Result<T, DbError>) -> bool {
    matches!(result, Err(error) if error.is_caused_by::<Fenced>())
}

#[tokio::test]
async fn a_second_server_waits_and_then_says_why_it_does_not_start() -> Result<()> {
    let test_db = TestDb::new().await?;
    let mut first = start(&test_db.url()).await?;
    let refused = start_with(&test_db.url(), SHORT).await.err();
    let refused = format!("{:#}", refused.context("two servers at once")?);
    assert!(refused.contains("another Zettel server"), "{refused}");
    // The first one does not notice anything.
    first.lock.check().await?;
    may_write(&first, &first.writer).await?;
    first.db.close().await;
    test_db.close().await
}

#[tokio::test]
async fn the_next_server_starts_as_soon_as_the_one_before_has_ended() -> Result<()> {
    let test_db = TestDb::new().await?;
    let url = test_db.url();
    let first = start(&url).await?;
    let mut second = pin!(start(&url));
    assert!(timeout(A_MOMENT, &mut second).await.is_err());
    let Started { db, lock, writer } = first;
    db.close().await;
    drop(lock);
    let second = timeout(Duration::from_secs(10), second).await??;
    assert_ne!(second.writer.epoch(), writer.epoch());
    may_write(&second, &second.writer).await?;
    assert!(is_fenced(&may_write(&second, &writer).await));
    second.db.close().await;
    test_db.close().await
}

#[tokio::test]
async fn an_empty_database_gets_its_tables_before_the_epoch() -> Result<()> {
    let test_db = TestDb::new().await?;
    sqlx::raw_sql("DROP SCHEMA public CASCADE; CREATE SCHEMA public")
        .execute(test_db.pool())
        .await?;
    let started = start(&test_db.url()).await?;
    may_write(&started, &started.writer).await?;
    started.db.close().await;
    test_db.close().await
}

/// The tables may change under a server that still believes that it has the lock. So it is shut out first.
#[tokio::test]
async fn the_old_server_is_shut_out_while_the_new_one_migrates() -> Result<()> {
    let test_db = TestDb::new().await?;
    let old = start(&test_db.url()).await?;
    end_the_lock(&test_db).await?;
    // Where the migrations begin, the new one has to wait.
    let mut held = test_db.pool().begin().await?;
    sqlx::query("LOCK TABLE _sqlx_migrations IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *held)
        .await?;
    let url = test_db.url();
    let mut new = pin!(start(&url));
    let shut_out = async {
        while !is_fenced(&may_write(&old, &old.writer).await) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::select! {
        started = &mut new => anyhow::bail!("it did not migrate: {started:?}"),
        in_time = timeout(Duration::from_secs(10), shut_out) => in_time.context("it can still write")?,
    }
    held.rollback().await?;
    let new = new.await?;
    may_write(&new, &new.writer).await?;
    old.db.close().await;
    new.db.close().await;
    test_db.close().await
}

/// What a server is storing at the moment another one takes over is stored, or it is not. It is not stored
/// after the other one has begun.
#[tokio::test]
async fn a_new_server_waits_for_a_save_that_is_being_stored() -> Result<()> {
    let test_db = TestDb::new().await?;
    let old = start(&test_db.url()).await?;
    let mut saving = old.db.body_pool.begin().await?;
    old.writer.hold(&mut saving).await?;
    end_the_lock(&test_db).await?;
    let url = test_db.url();
    let mut new = pin!(start(&url));
    assert!(
        timeout(A_MOMENT, &mut new).await.is_err(),
        "it did not wait"
    );
    saving.commit().await?;
    let new = new.await?;
    assert!(is_fenced(&may_write(&old, &old.writer).await));
    old.db.close().await;
    new.db.close().await;
    test_db.close().await
}

/// A server that has stopped answering in the middle of a write. Postgres gives it up after 10 s, so a new one
/// waits no longer than that, and if it does it says for whom.
#[tokio::test]
async fn a_new_server_says_what_it_waits_for_and_does_not_wait_for_ever() -> Result<()> {
    let test_db = TestDb::new().await?;
    let old = start(&test_db.url()).await?;
    // On any connection, and not only on those that have shorter limits anyway.
    let mut writing = old.db.pool.begin().await?;
    old.writer.hold(&mut writing).await?;
    let (session, limit): (i32, String) = sqlx::query_as(
        "SELECT pg_backend_pid(), current_setting('idle_in_transaction_session_timeout')",
    )
    .fetch_one(&mut *writing)
    .await?;
    assert_eq!(limit, "10s");
    end_the_lock(&test_db).await?;
    let refused = start_with(&test_db.url(), SHORT).await.err();
    let refused = format!("{:#}", refused.context("it did not wait")?);
    assert!(refused.contains("has not finished"), "{refused}");
    assert!(
        refused.contains(&format!("{session} (idle in transaction")),
        "{refused}"
    );
    writing.rollback().await?;
    let limit: String = sqlx::query_scalar("SHOW idle_in_transaction_session_timeout")
        .fetch_one(&old.db.pool)
        .await?;
    assert_eq!(limit, "1min", "only for that transaction");
    let new = start(&test_db.url()).await?;
    old.db.close().await;
    new.db.close().await;
    test_db.close().await
}

/// Holds the right to write for a while, as a save does.
async fn hold_for_a_while(db: &Db, writer: &Writer) -> Result<(), DbError> {
    let mut tx = db.body_pool.begin().await?;
    writer.hold(&mut tx).await?;
    tokio::time::sleep(Duration::from_millis(400)).await;
    Ok(tx.commit().await?)
}

/// There is always a save which has the right to write, so an `UPDATE` alone would wait for luck: Postgres lets
/// those who share a row pass whoever wants it for themselves.
#[tokio::test]
async fn a_new_server_gets_its_turn_among_saves_that_never_stop() -> Result<()> {
    let test_db = TestDb::new().await?;
    let old = start(&test_db.url()).await?;
    let mut saves = JoinSet::new();
    for number in 0..8 {
        let (db, writer) = (old.db.clone(), old.writer.clone());
        saves.spawn(async move {
            tokio::time::sleep(Duration::from_millis(50 * number)).await;
            let mut saved = Ok(());
            while saved.is_ok() {
                saved = hold_for_a_while(&db, &writer).await;
            }
            saved
        });
    }
    tokio::time::sleep(A_MOMENT).await;
    assert!(saves.try_join_next().is_none(), "one has failed");
    end_the_lock(&test_db).await?;
    let new = timeout(Duration::from_secs(15), start(&test_db.url())).await??;
    while let Some(ended) = saves.join_next().await {
        let ended = ended?;
        assert!(is_fenced(&ended), "{ended:?}");
    }
    old.db.close().await;
    new.db.close().await;
    test_db.close().await
}

/// One has the right to write and waits for a page, another has the page and asks for the right, behind the
/// new server. So all three wait for each other, until Postgres notices and lets the last one pass.
#[tokio::test]
async fn a_new_server_that_waits_undoes_nobodys_work() -> Result<()> {
    let test_db = TestDb::new().await?;
    let old = start(&test_db.url()).await?;
    end_the_lock(&test_db).await?;
    sqlx::raw_sql("CREATE TABLE pages_of (n INT); INSERT INTO pages_of VALUES (1)")
        .execute(test_db.pool())
        .await?;
    let share = "SELECT 1 FROM server_writer FOR SHARE";
    let page = "SELECT 1 FROM pages_of FOR UPDATE";
    let (mut saving, mut importing) =
        (test_db.pool().begin().await?, test_db.pool().begin().await?);
    sqlx::query(share).execute(&mut *saving).await?;
    sqlx::query(page).execute(&mut *importing).await?;
    let waiting = async |count: u64| {
        let waiting = "SELECT 1 FROM pg_stat_activity
                        WHERE datname = current_database() AND wait_event_type = 'Lock'";
        while test_db.run(waiting, &[]).await? < count {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        anyhow::Ok(())
    };
    let url = test_db.url();
    let (new, saved, imported) = tokio::join!(
        start(&url),
        async {
            waiting(1).await?;
            sqlx::query(page).execute(&mut *saving).await?;
            anyhow::Ok(saving.commit().await?)
        },
        async {
            waiting(2).await?;
            sqlx::query(share).execute(&mut *importing).await?;
            anyhow::Ok(importing.commit().await?)
        }
    );
    saved?;
    imported?;
    let new = new?;
    may_write(&new, &new.writer).await?;
    old.db.close().await;
    new.db.close().await;
    test_db.close().await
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
    let refused = start_with(&test_db.url(), SHORT).await;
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
    let mut other = test_db.pool().acquire().await?;
    assert!(try_lock(&mut other).await?);
    assert_eq!(take_back(&mut lock, &writer).await?, TakenBack::Held);
    // This connection is alive, and that says nothing.
    assert!(matches!(lock.check().await, Err(DbError::Unavailable(_))));
    sqlx::query("SELECT pg_advisory_unlock_all()")
        .execute(&mut *other)
        .await?;
    assert_eq!(take_back(&mut lock, &writer).await?, TakenBack::Yes);
    db.close().await;
    drop(other);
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
    let mut taken = taken;
    for _ in 0..50 {
        if taken == TakenBack::Yes {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        taken = take_back(&mut lock, &writer).await?;
    }
    assert_eq!(taken, TakenBack::Yes);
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
            .fetch_one(&mut started.lock.conn)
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

#[tokio::test]
async fn pages_of_a_newer_server_are_damaged_only_until_one_knows_them() -> Result<()> {
    let test_db = TestDb::new().await?;
    let world = World::create(&test_db).await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    BodyWorld::create(&test_db, &world.a, &pages).await?;
    let (known, newer) = (DOC_SCHEMA_VERSION, DOC_SCHEMA_VERSION + 1);
    for (page, version) in [(pages.child, known), (pages.extended, newer)] {
        let (page, version) = (page.0.to_string(), version.to_string());
        let marked = test_db
            .run(
                "UPDATE page_doc SET damage = 'schema', schema_version = $2::int WHERE page_id = $1::uuid",
                &[&page, &version],
            )
            .await?;
        assert_eq!(marked, 1);
    }
    let started = start(&test_db.url()).await?;
    let damaged = test_db.texts(
        "SELECT p.title || ' ' || d.damage FROM page_doc d JOIN pages p ON p.id = d.page_id
          WHERE d.damage IS NOT NULL ORDER BY 1",
        &[],
    );
    let titles: Vec<Option<String>> = damaged.await?;
    let damages: Vec<_> = titles.iter().flatten().collect();
    assert_eq!(damages.len(), 2, "{damages:?}");
    assert!(
        damages.iter().any(|page| page.starts_with("Broken")),
        "{damages:?}"
    );
    assert!(
        damages.iter().any(|page| page.ends_with("schema")),
        "{damages:?}"
    );
    started.db.close().await;
    test_db.close().await
}
