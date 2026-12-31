//! Two servers on one database, and what the old one may still write. The database is the same for all of
//! them, so each of these starts its own servers. What becomes of the lock itself is in `lock_tests.rs`.

use std::pin::pin;
use std::sync::atomic::{AtomicU32, Ordering};

use anyhow::Result;
use tokio::time::timeout;
use zettel_test_support::fixtures::{BodyWorld, PageWorld, World};
use zettel_test_support::{TestDb, until};

use super::*;
use crate::body::lock::tests::{AsAServer, SHORT, end_the_lock, take_back};
use crate::body::{TakenBack, known_migrations};

const A_MOMENT: Duration = Duration::from_millis(300);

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
    let shut_out = until("the old server is shut out", async || {
        Ok(is_fenced(&may_write(&old, &old.writer).await))
    });
    tokio::select! {
        started = &mut new => anyhow::bail!("it did not migrate: {started:?}"),
        shut_out = shut_out => shut_out?,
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

/// A save that waits for the right to write. It does so behind a new server, and behind nobody else.
const A_SAVE_WAITS: &str = "SELECT pid::text FROM pg_stat_activity
                             WHERE datname = current_database() AND wait_event_type = 'Lock'
                               AND query LIKE '%FROM server_writer WHERE epoch%'";

/// How many times a save has got the right to write, and how many saves have had it once.
struct Turns<'a> {
    taken: AtomicU32,
    under_way: AtomicU32,
    test_db: &'a TestDb,
}

/// Holds the right to write as a save does, and keeps it until the next save has it as well: there is no
/// moment at which nobody has it. Only when the next one has to wait for it does this one end without it.
async fn hold_until_the_next(old: &Started, turns: &Turns<'_>) -> Result<(), DbError> {
    let mut tx = old.db.body_pool.begin().await?;
    old.writer.hold(&mut tx).await?;
    let mine = turns.taken.fetch_add(1, Ordering::Relaxed) + 1;
    let next = until("the next save has the right, or waits for it", async || {
        Ok(turns.taken.load(Ordering::Relaxed) > mine
            || !turns.test_db.texts(A_SAVE_WAITS, &[]).await?.is_empty())
    });
    next.await.map_err(DbError::Internal)?;
    Ok(tx.commit().await?)
}

/// Saves again and again, until it may not.
async fn save_for_ever(old: &Started, turns: &Turns<'_>) -> Result<(), DbError> {
    let mut saved = hold_until_the_next(old, turns).await;
    turns.under_way.fetch_add(1, Ordering::Relaxed);
    while saved.is_ok() {
        saved = hold_until_the_next(old, turns).await;
    }
    saved
}

/// There is always a save which has the right to write, so an `UPDATE` alone would wait for luck: Postgres lets
/// those who share a row pass whoever wants it for themselves.
#[tokio::test]
async fn a_new_server_gets_its_turn_among_saves_that_never_stop() -> Result<()> {
    let test_db = TestDb::new().await?;
    let old = start(&test_db.url()).await?;
    let turns = Turns {
        taken: AtomicU32::new(0),
        under_way: AtomicU32::new(0),
        test_db: &test_db,
    };
    let new = {
        let saves = (0..3).map(|_| save_for_ever(&old, &turns));
        let mut saves = pin!(futures_util::future::join_all(saves));
        let mut takes_over = pin!(async {
            until("every save has had its first turn", async || {
                Ok(turns.under_way.load(Ordering::Relaxed) == 3)
            })
            .await?;
            end_the_lock(&test_db).await?;
            anyhow::Ok(timeout(Duration::from_secs(15), start(&test_db.url())).await??)
        });
        // The saves end when the new server has its turn, and not before: if it gets none, they are not waited for.
        let (new, ended) = tokio::select! {
            new = &mut takes_over => (new?, saves.await),
            ended = &mut saves => (takes_over.await?, ended),
        };
        for ended in ended {
            assert!(is_fenced(&ended), "{ended:?}");
        }
        new
    };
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
    let url = test_db.url();
    let (new, saved, imported) = tokio::join!(
        start(&url),
        async {
            test_db.until_waiting(1).await?;
            sqlx::query(page).execute(&mut *saving).await?;
            anyhow::Ok(saving.commit().await?)
        },
        async {
            test_db.until_waiting(2).await?;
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

/// A database of the version before this one, for which a start or `zettel migrate` has something to do, and
/// how many migrations this version has.
async fn of_the_version_before() -> Result<(TestDb, usize)> {
    let known = known_migrations();
    let [.., (before, _), _] = &known[..] else {
        anyhow::bail!("there is no version before this one");
    };
    Ok((TestDb::left_at(Some(*before)).await?, known.len()))
}

/// How many migrations are applied, and which start may write.
async fn tables_and_writer(db: &TestDb) -> Result<Vec<Option<String>>> {
    db.texts(
        "SELECT (SELECT count(*) FROM _sqlx_migrations) || ' applied, and may write: ' ||
                coalesce((SELECT epoch::text FROM server_writer), 'nobody')",
        &[],
    )
    .await
}

fn is_up_to_date(found: &[Option<String>], known: usize) -> bool {
    let begins = format!("{known} applied, and may write: ");
    let found = found.first().and_then(Option::as_deref);
    found.is_some_and(|found| found.starts_with(&begins) && !found.ends_with("nobody"))
}

/// The words are in the reference, where somebody looks who has just read them.
#[tokio::test]
async fn beside_a_server_migrate_changes_nothing_and_says_what_to_do() -> Result<()> {
    let (test_db, known) = of_the_version_before().await?;
    let before = tables_and_writer(&test_db).await?;
    let server = AsAServer::on(&test_db).await?;
    let refused = migrate_with(&test_db.url(), SHORT).await.err();
    let refused = format!("{:#}", refused.context("it went on beside a server")?);
    assert!(refused.contains("a Zettel server is running"), "{refused}");
    let reference = include_str!("../../../../docs/configuration.md");
    let printed = format!("Error: {refused}\n");
    assert!(reference.contains(&printed), "{refused}");
    // So is how long it waits, which is the number that it waits.
    let waits = format!("up to {} seconds", PATIENCE.limit.as_secs());
    assert!(reference.contains(&waits), "{waits}");
    assert_eq!(tables_and_writer(&test_db).await?, before);

    server.stop().await?;
    migrate_with(&test_db.url(), SHORT).await?;
    let after = tables_and_writer(&test_db).await?;
    assert!(is_up_to_date(&after, known), "{after:?}");
    // It has let go of the lock, so a server can start.
    AsAServer::on(&test_db).await?.stop().await?;
    test_db.close().await
}

/// The sessions that have asked for the lock of the server last, but for `$1`.
const ASKING: &str = "SELECT 'asks' FROM pg_stat_activity
                       WHERE datname = current_database() AND pid::text <> $1
                         AND query LIKE 'SELECT pg_try_advisory_lock%'";

/// As after `docker compose stop`, or after scaling to zero, while the old server is still ending.
#[tokio::test]
async fn migrate_waits_for_a_server_that_is_stopping() -> Result<()> {
    let (test_db, known) = of_the_version_before().await?;
    let before = tables_and_writer(&test_db).await?;
    let mut server = AsAServer::on(&test_db).await?;
    let session = server.session().await?;
    let url = test_db.url();
    let mut migrating = pin!(migrate(&url));
    let asked = until("it has asked for the lock", async || {
        Ok(!test_db.texts(ASKING, &[&session]).await?.is_empty())
    });
    tokio::select! {
        migrated = &mut migrating => anyhow::bail!("it did not wait: {migrated:?}"),
        asked = asked => asked?,
    }
    assert_eq!(tables_and_writer(&test_db).await?, before);
    server.stop().await?;
    migrating.await?;
    let after = tables_and_writer(&test_db).await?;
    assert!(is_up_to_date(&after, known), "{after:?}");
    test_db.close().await
}

/// A server of the version before, on a database that it has left as it found it: it has the lock, and may write.
async fn a_server_of_the_version_before(test_db: &TestDb) -> Result<Started> {
    let url = test_db.url();
    let options = read_url(&url)?;
    let waiting = Waiting::connect(&url, &options, SHORT).await?;
    let db = connect_pools(options).await?;
    let began = Instant::now();
    let own = {
        let mut other = db.body_pool.acquire().await?;
        waiting.own_session(&mut other).await?
    };
    let mut lock = own.take(began, SHORT, Asks::Server).await?;
    let writer = new_epoch(lock.conn(), began, SHORT).await?;
    Ok(Started { db, lock, writer })
}

/// A server can have lost its lock without knowing it. `zettel migrate` shuts it out before the tables change,
/// as a server that starts does, and it hears so when it asks.
///
/// The old server asks for its right to write in `server_writer` while the newest migration has run and waits
/// to be stored. So this needs a newest migration that leaves `server_writer` alone: one that alters it holds
/// that table, and the old server is told that the database is busy and never that it is shut out. When such a
/// migration comes, leave this database one migration earlier (`of_the_version_before`), or wait for the old
/// server to be shut out only after the migrations are stored.
#[tokio::test]
async fn migrate_shuts_out_a_server_that_has_lost_its_lock_before_the_tables_change() -> Result<()>
{
    let (test_db, known) = of_the_version_before().await?;
    let mut old = a_server_of_the_version_before(&test_db).await?;
    may_write(&old, &old.writer).await?;
    end_the_lock(&test_db).await?;
    // A migration is stored together with the line that says so. That line has to wait here, so no table
    // has changed yet for anybody else.
    let mut held = test_db.pool().begin().await?;
    sqlx::query("LOCK TABLE _sqlx_migrations IN EXCLUSIVE MODE")
        .execute(&mut *held)
        .await?;
    let url = test_db.url();
    let mut migrating = pin!(migrate(&url));
    let shut_out = until("the old server is shut out", async || {
        Ok(is_fenced(&may_write(&old, &old.writer).await))
    });
    tokio::select! {
        migrated = &mut migrating => anyhow::bail!("it did not wait: {migrated:?}"),
        shut_out = shut_out => shut_out?,
    }
    let applied = "SELECT count(*)::text FROM _sqlx_migrations";
    let applied = test_db.texts(applied, &[]).await?;
    assert_eq!(applied, [Some((known - 1).to_string())]);
    held.rollback().await?;
    migrating.await?;
    let after = tables_and_writer(&test_db).await?;
    assert!(is_up_to_date(&after, known), "{after:?}");
    let taken = take_back(&mut old.lock, &old.writer).await?;
    assert_eq!(taken, TakenBack::Replaced);
    old.db.close().await;
    test_db.close().await
}

/// Where nothing is to apply, the tables do not change, so nobody has to be shut out. A backup that is brought
/// to a database of its own to be looked at stays the backup: no row of it is another one afterwards.
#[tokio::test]
async fn migrate_changes_no_row_of_a_database_that_is_up_to_date() -> Result<()> {
    let test_db = TestDb::new().await?;
    let Started { db, lock, .. } = start(&test_db.url()).await?;
    db.close().await;
    drop(lock);
    let before = tables_and_writer(&test_db).await?;
    assert!(
        is_up_to_date(&before, known_migrations().len()),
        "{before:?}"
    );
    let started_at = "SELECT started_at::text FROM server_writer";
    let begun = test_db.texts(started_at, &[]).await?;
    migrate(&test_db.url()).await?;
    assert_eq!(tables_and_writer(&test_db).await?, before);
    assert_eq!(test_db.texts(started_at, &[]).await?, begun);
    test_db.close().await
}

/// Tables of a later version are not these. It leaves all of them as they are, also where one of its own
/// migrations is missing among them, and says what `zettel verify` says of such a database.
#[tokio::test]
async fn migrate_leaves_tables_of_a_later_version_alone() -> Result<()> {
    let (test_db, _) = of_the_version_before().await?;
    let later =
        "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
                 VALUES (99991231000000, 'from the future', TRUE, '', 0)";
    test_db.run(later, &[]).await?;
    let before = tables_and_writer(&test_db).await?;
    let refused = migrate_with(&test_db.url(), SHORT).await.err();
    let refused = format!("{:#}", refused.context("it took them for its own")?);
    assert!(refused.contains("newer version of Zettel"), "{refused}");
    let reference = include_str!("../../../../docs/configuration.md");
    let printed = format!("Error: {refused}\n");
    assert!(reference.contains(&printed), "{refused}");
    assert_eq!(tables_and_writer(&test_db).await?, before);
    test_db.close().await
}
