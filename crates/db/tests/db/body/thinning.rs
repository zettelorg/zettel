//! Which versions of a page are left as they get older, and how much is read for that.

use std::collections::BTreeSet;

use anyhow::{Result, ensure};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use zettel_api::{PageId, VersionId, VersionName};
use zettel_db::Db;
use zettel_db::body::Writer;
use zettel_test_support::until;

use super::history::many;
use super::support::Server;

const A_DAY: i64 = 24 * 60;

async fn thin(db: &Db, writer: &Writer) -> Result<usize> {
    let mut looked_at = 0;
    loop {
        match db.thin_versions(writer).await? {
            0 => return Ok(looked_at),
            some => looked_at += some,
        }
    }
}

/// Everything on a page is older by so many minutes.
async fn wait(pool: &PgPool, page: PageId, minutes: i64) -> Result<()> {
    let older = "UPDATE page_revision SET created_at = created_at - make_interval(mins => $2::int) WHERE page_id = $1";
    let older = sqlx::query(older).bind(page.0).bind(minutes);
    older.execute(pool).await?;
    Ok(())
}

/// The numbers of the stretches of so many seconds that have a version, and how many versions there are in them, among
/// those that are from `from` up to `to` minutes old.
async fn kept(
    pool: &PgPool,
    page: PageId,
    seconds: i64,
    (from, to): (i64, i64),
) -> Result<(usize, usize)> {
    let stretches: Vec<i64> = sqlx::query_scalar(
        "SELECT floor(extract(epoch FROM created_at) / $2)::bigint FROM page_revision
          WHERE page_id = $1 AND created_at <= now() - make_interval(mins => $3::int)
            AND created_at > now() - make_interval(mins => $4::int)",
    )
    .bind(page.0)
    .bind(seconds)
    .bind(from)
    .bind(to)
    .fetch_all(pool)
    .await?;
    let versions = stretches.len();
    let stretches: BTreeSet<_> = stretches.into_iter().collect();
    Ok((stretches.len(), versions))
}

#[tokio::test]
async fn a_page_with_thousands_of_versions_keeps_what_the_schedule_says() -> Result<()> {
    let server = Server::start().await?;
    let (page, pool) = (server.pages.restricted, server.test_db.pool());
    // One a minute for ten days.
    let days = 10;
    many(&server, page, i32::try_from(days * A_DAY)?).await?;
    let named =
        "UPDATE page_revision SET name = 'Named' WHERE page_id = $1 AND seq IN (3, 5000, 14000)";
    server.run(named, page).await?;
    thin(server.db(), server.writer()).await?;

    let ages = [
        (10 * 60, (20, A_DAY - 10)),
        (60 * 60, (A_DAY + 60, 7 * A_DAY - 60)),
        (24 * 60 * 60, (8 * A_DAY, days * A_DAY)),
    ];
    for (seconds, between) in ages {
        let (stretches, versions) = kept(pool, page, seconds, between).await?;
        let minutes = between.1 - between.0;
        let expected = usize::try_from(minutes * 60 / seconds)?;
        ensure!(
            stretches.abs_diff(expected) <= 1,
            "{stretches} stretches of {seconds} seconds have one, and not {expected}"
        );
        // One of them has a name and is not the last of its stretch.
        ensure!(versions <= stretches + 1, "{versions} in {stretches}");
    }
    let names = "SELECT seq::text FROM page_revision WHERE name = 'Named' ORDER BY seq";
    let names = server.test_db.texts(names, &[]).await?;
    assert_eq!(names.len(), 3);
    let newest = "SELECT max(seq)::text FROM page_revision WHERE page_id = $1::uuid";
    let newest = server.test_db.texts(newest, &[&page.0.to_string()]).await?;
    assert_eq!(newest, [Some((days * A_DAY).to_string())]);

    // After half a year there is one for each month, the newest one, and those with a name.
    wait(pool, page, 180 * A_DAY).await?;
    thin(server.db(), server.writer()).await?;
    let left: Vec<(i64, bool, bool)> = sqlx::query_as(
        "SELECT seq, name IS NOT NULL,
                lead(date_trunc('month', created_at, 'UTC')) OVER (ORDER BY seq)
                  IS NOT DISTINCT FROM date_trunc('month', created_at, 'UTC')
           FROM page_revision WHERE page_id = $1 ORDER BY seq",
    )
    .bind(page.0)
    .fetch_all(pool)
    .await?;
    ensure!((4..=5).contains(&left.len()), "{left:?}");
    for (_, is_named, is_followed) in &left {
        ensure!(*is_named || !is_followed, "{left:?}");
    }
    server.close().await
}

/// A program writes a page anew three times within ten minutes. What it was told is the way back stays for a week, and what
/// a person had written before that for 90 days.
#[tokio::test]
async fn the_ways_back_from_several_replaces_stay_as_long_as_they_are_worth_it() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.restricted;
    many(&server, page, 5).await?;
    for sql in [
        // All of the same ten minutes.
        "UPDATE page_revision SET created_at = date_trunc('day', now()) - interval '1 hour' + make_interval(secs => seq)
          WHERE page_id = $1",
        "UPDATE page_revision SET cause = 'before_replace' WHERE page_id = $1 AND seq IN (2, 3, 4)",
        "UPDATE page_revision SET contributor_vias = '{mcp}', contributor_tokens = '{Claude}' WHERE page_id = $1 AND seq > 2",
    ] {
        server.run(sql, page).await?;
    }
    let left = async || {
        let left = "SELECT seq::text FROM page_revision WHERE page_id = $1::uuid ORDER BY seq";
        let left = server.test_db.texts(left, &[&page.0.to_string()]).await?;
        anyhow::Ok(left.into_iter().flatten().collect::<Vec<_>>().join(" "))
    };
    // On the first day, then after 1, 5, 8 and 60 days, and at last after 100.
    for (more, expected) in [
        (0, "2 3 4 5"),
        (1, "2 3 4 5"),
        (4, "2 3 4 5"),
        (3, "2 5"),
        (52, "2 5"),
        (40, "5"),
    ] {
        wait(server.test_db.pool(), page, more * A_DAY).await?;
        thin(server.db(), server.writer()).await?;
        assert_eq!(left().await?, expected, "{more} days more");
    }
    server.close().await
}

/// The rows of versions that this connection has read so far, in the table and in its indexes.
async fn read(pool: &PgPool) -> Result<i64> {
    sqlx::query("SELECT pg_stat_force_next_flush()")
        .execute(pool)
        .await?;
    let read = sqlx::query_scalar(
        "SELECT (SELECT seq_tup_read FROM pg_stat_user_tables WHERE relname = 'page_revision')
              + (SELECT sum(idx_tup_read) FROM pg_stat_user_indexes WHERE relname = 'page_revision')::bigint",
    );
    Ok(read.fetch_one(pool).await?)
}

/// Ends all connections but this one and the lock of the server. Each says what it has read when it ends, or else up
/// to ten seconds later, when it would be counted for something else.
async fn end_all_others(server: &Server, pool: &PgPool) -> Result<()> {
    server.db().close().await;
    server.test_db.pool().close().await;
    until("the other connections have ended", async || {
        let others: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity
              WHERE datname = current_database() AND backend_type = 'client backend' AND pid <> pg_backend_pid()",
        )
        .fetch_one(pool)
        .await?;
        Ok(others <= 1)
    })
    .await
}

/// Thousands of versions are due among thousands of others, and then those that become due within an hour. `analyze`:
/// Postgres knows how many there are of what. It does not if the table has just been filled.
async fn is_read_once(analyze: bool) -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.restricted;
    for sql in [
        "ALTER TABLE page_revision SET (autovacuum_enabled = false)",
        // Of pages that nobody writes on any more.
        "INSERT INTO page_revision (workspace_id, id, page_id, generation, seq, writer, schema_version, cause, title,
                                    blocks, contributors, created_at, thinned)
         SELECT workspace_id, uuidv7(), id, 7, n, uuidv7(), 1, 'auto', 'x', '[]', '{}',
                now() - make_interval(days => 1000 + n), 4
           FROM pages, generate_series(1, 2000) n",
    ] {
        server.test_db.run(sql, &[]).await?;
    }
    many(&server, page, 5_000).await?;
    let pool = PgPoolOptions::new().max_connections(1);
    let pool = pool.connect(&server.test_db.url()).await?;
    let db = Db::from_pool(pool.clone());
    end_all_others(&server, &pool).await?;
    if analyze {
        sqlx::query("ANALYZE page_revision").execute(&pool).await?;
    }
    let costs = async |what: &str| {
        let before = read(&pool).await?;
        let looked_at = thin(&db, server.writer()).await?;
        let cost = read(&pool).await? - before;
        println!("{what}: {cost} for {looked_at}");
        // In the index of its step, the next one of its page, and itself when it is deleted or marked, also as it was
        // before that.
        let most = 12 * i64::try_from(looked_at)? + 100;
        ensure!(
            cost <= most,
            "{what} reads {cost} rows, and may read {most}"
        );
        anyhow::Ok(looked_at)
    };
    assert_eq!(costs("all that is due").await?, 4_990);
    // As Postgres does by itself after so many were deleted.
    sqlx::query("VACUUM page_revision").execute(&pool).await?;
    assert_eq!(costs("nothing").await?, 0);
    wait(&pool, page, 60).await?;
    sqlx::query("VACUUM page_revision").execute(&pool).await?;
    let later = costs("an hour later").await?;
    ensure!((6..=20).contains(&later), "{later} are due");
    db.close().await;
    server.close().await
}

#[tokio::test]
async fn only_what_has_become_old_enough_is_read() -> Result<()> {
    is_read_once(true).await
}

#[tokio::test]
async fn nor_is_more_read_before_postgres_knows_the_table() -> Result<()> {
    is_read_once(false).await
}

/// Whoever gives a version a name while it is about to be deleted has it, or is told that it is gone.
#[tokio::test]
async fn a_version_that_gets_a_name_is_not_deleted() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.restricted;
    many(&server, page, 100).await?;
    let versions =
        "SELECT id::text FROM page_revision WHERE page_id = $1::uuid ORDER BY seq LIMIT 60";
    let versions = server
        .test_db
        .texts(versions, &[&page.0.to_string()])
        .await?;
    let name = VersionName::try_from("Mine".to_owned())?;
    let naming = async {
        let mut named = BTreeSet::new();
        for version in versions.iter().flatten() {
            let version = VersionId(version.parse()?);
            let renamed = server
                .db()
                .rename_version(&server.scope, page, version, Some(&name));
            if renamed.await.is_ok() {
                named.insert(version.0.to_string());
            }
        }
        anyhow::Ok(named)
    };
    let thinning = async {
        for _ in 0..20 {
            server.db().thin_versions(server.writer()).await?;
            tokio::task::yield_now().await;
        }
        anyhow::Ok(())
    };
    let (named, ()) = tokio::try_join!(naming, thinning)?;
    let stored = "SELECT id::text FROM page_revision WHERE name IS NOT NULL";
    let stored = server.test_db.texts(stored, &[]).await?;
    let stored: BTreeSet<_> = stored.into_iter().flatten().collect();
    assert_eq!(stored, named);
    server.close().await
}

/// A version from before it was written down has only people, and the next one that stays says all that is known.
#[tokio::test]
async fn who_has_written_and_through_what_is_known_of_the_version_that_stays() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.restricted;
    many(&server, page, 3).await?;
    for sql in [
        // All of the same ten minutes, long ago.
        "UPDATE page_revision SET created_at = '2026-01-05 10:00Z'::timestamptz + make_interval(secs => seq) WHERE page_id = $1",
        "UPDATE page_revision SET contributor_vias = '{mcp}', contributor_tokens = '{Claude}' WHERE page_id = $1 AND seq = 2",
        "UPDATE page_revision SET contributor_vias = '{NULL}', contributor_tokens = '{NULL}' WHERE page_id = $1 AND seq = 3",
    ] {
        server.run(sql, page).await?;
    }
    thin(server.db(), server.writer()).await?;
    let left = "SELECT concat_ws(' ', seq, contributor_vias, contributor_tokens, cardinality(contributors),
                                 contributors[1] = contributors[2]) FROM page_revision WHERE page_id = $1::uuid";
    let left = server.test_db.texts(left, &[&page.0.to_string()]).await?;
    assert_eq!(left, [Some("3 {NULL,mcp} {NULL,Claude} 2 t".to_owned())]);
    server.close().await
}
