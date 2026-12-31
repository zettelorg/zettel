//! What becomes of uploads that broke off, and of the bytes of files that are gone.

use std::time::Duration;

use anyhow::Result;
use zettel_api::{AccessLevel, PartOf, WorkspaceSlug};
use zettel_db::files::{DEAD_AFTER, LEAST_SPEED, Upload};
use zettel_db::{Refusal, Scope};

use super::support::{Stage, content, name, put, stored, with_connections, with_one_connection};
use crate::support::{eventually, refusal, scope};

/// An upload that has come but for its end.
async fn begun(stage: &Stage, size: usize) -> Result<Upload> {
    let upload = stage
        .begin(&stage.member, stage.pages.root, size as u64)
        .await?;
    put(upload.blob(), &content(size)).await?;
    Ok(upload)
}

async fn age(stage: &Stage, by: Duration) -> Result<u64> {
    let age = "UPDATE blobs SET created_at = created_at - $1::interval WHERE state = 'uploading'";
    let by = format!("{} seconds", by.as_secs());
    stage.test_db.run(age, &[&by]).await
}

#[tokio::test]
async fn an_upload_that_is_given_up_leaves_nothing() -> Result<()> {
    let stage = Stage::new().await?;
    drop(begun(&stage, 700_000).await?);
    // Whoever cleans up need not look every moment.
    tokio::time::timeout(Duration::from_secs(5), stage.db.dropped()).await?;
    assert_eq!(stage.blobs("uploading").await?, 0);
    assert_eq!(stage.chunks().await?, 3);
    stage.db.clean_up_dropped().await;
    assert_eq!(stage.chunks().await?, 0);
    // Closing waits for one that has just begun to go.
    let db = with_one_connection(&stage).await?;
    let page = db
        .page_access(&stage.member, stage.pages.root, AccessLevel::Edit)
        .await?;
    let upload = db.begin_upload(&page, name("file")?, 700_000).await?;
    put(upload.blob(), &content(700_000)).await?;
    drop(upload);
    db.close().await;
    assert_eq!(stage.blobs("uploading").await?, 0);
    stage.close().await
}

/// As if the server had been killed: nobody drops anything.
#[tokio::test]
async fn what_a_dead_server_left_goes_after_a_day() -> Result<()> {
    let stage = Stage::new().await?;
    // Files, which stay however old they are.
    let old = "UPDATE blobs SET created_at = '2001-01-01'";
    stage.test_db.run(old, &[]).await?;
    let hour = Duration::from_secs(3600);
    // More than are looked up at once.
    let add = "INSERT INTO blobs (workspace_id, id, store_id, state, size_bytes, charged_bytes)
               SELECT $1::uuid, uuidv7(), 1, 'uploading', 5, storage_charge(5)
                 FROM generate_series(1, 205)";
    stage
        .test_db
        .run(add, &[&stage.world.a.id.0.to_string()])
        .await?;
    let chunks = "INSERT INTO blob_chunks (workspace_id, blob_id, seq, data)
                  SELECT workspace_id, id, 0, 'bytes' FROM blobs WHERE state = 'uploading'";
    assert_eq!(stage.test_db.run(chunks, &[]).await?, 205);
    age(&stage, DEAD_AFTER - hour).await?;
    stage.db.clean_up().await;
    assert_eq!(
        (stage.blobs("uploading").await?, stage.chunks().await?),
        (205, 205)
    );
    age(&stage, hour).await?;
    stage.db.clean_up().await;
    assert_eq!(
        (stage.blobs("uploading").await?, stage.chunks().await?),
        (0, 0)
    );
    assert_eq!(stage.blobs("ready").await?, 1);
    assert!(
        stage
            .test_db
            .texts("SELECT blob_id::text FROM dropped_blobs", &[])
            .await?
            .is_empty()
    );
    stage.close().await
}

/// Whoever sends a large file as slowly as they may needs more than a day for it.
#[tokio::test]
async fn a_large_upload_has_the_time_that_it_may_take() -> Result<()> {
    let stage = Stage::new().await?;
    let add = "INSERT INTO blobs (workspace_id, id, store_id, state, size_bytes, charged_bytes)
               SELECT $1::uuid, uuidv7(), 1, 'uploading', 8589934592, storage_charge(8589934592)";
    stage
        .test_db
        .run(add, &[&stage.world.a.id.0.to_string()])
        .await?;
    let all_of_it = Duration::from_secs(8 * 1024 * 1024 * 1024 / u64::from(LEAST_SPEED));
    let minute = Duration::from_secs(60);
    age(&stage, all_of_it + DEAD_AFTER - minute).await?;
    assert_eq!(stage.db.drop_dead_uploads().await?, 0);
    age(&stage, 2 * minute).await?;
    assert_eq!(stage.db.drop_dead_uploads().await?, 1);
    stage.close().await
}

/// As an import does that was not cleaned up after a crash.
#[tokio::test]
async fn one_that_something_points_at_does_not_keep_the_others() -> Result<()> {
    let stage = Stage::new().await?;
    let uploads = [begun(&stage, 10).await?, begun(&stage, 10).await?];
    let point = "CREATE TABLE pointing AS SELECT workspace_id, id FROM blobs
                  WHERE state = 'uploading' ORDER BY created_at, id LIMIT 1";
    stage.test_db.run(point, &[]).await?;
    let key = "ALTER TABLE pointing ADD FOREIGN KEY (workspace_id, id) REFERENCES blobs";
    stage.test_db.run(key, &[]).await?;
    age(&stage, DEAD_AFTER).await?;
    assert_eq!(stage.db.drop_dead_uploads().await?, 1);
    assert_eq!(stage.blobs("uploading").await?, 1);
    drop(uploads);
    stage.close().await
}

#[tokio::test]
async fn an_upload_that_was_cleaned_up_becomes_no_file() -> Result<()> {
    let stage = Stage::new().await?;
    let upload = begun(&stage, 10).await?;
    age(&stage, DEAD_AFTER).await?;
    assert_eq!(stage.db.drop_dead_uploads().await?, 1);
    let finished = stage.db.finish_upload(upload, stored(&content(10))).await;
    assert_eq!(refusal(finished)?, Refusal::UPLOAD_ENDED);
    let page = stage
        .db
        .page_access(&stage.member, stage.pages.root, AccessLevel::View);
    assert!(
        stage
            .db
            .page_files(&page.await?, PartOf::default())
            .await?
            .items
            .is_empty()
    );
    stage.close().await
}

/// Both at the same time: either it is a file with all its bytes, or it is none.
#[tokio::test]
async fn a_file_that_is_being_made_is_whole_or_gone() -> Result<()> {
    let stage = Stage::new().await?;
    for _ in 0..20 {
        let upload = begun(&stage, 600_000).await?;
        age(&stage, DEAD_AFTER).await?;
        let done = stored(&content(600_000));
        let (finished, dropped) = tokio::join!(
            stage.db.finish_upload(upload, done),
            stage.db.drop_dead_uploads(),
        );
        dropped?;
        stage.db.delete_dropped_chunks().await?;
        let broken = "SELECT f.id::text FROM files f JOIN blobs b ON b.id = f.blob_id
                       WHERE b.size_bytes <> (SELECT coalesce(sum(octet_length(c.data)), 0)
                                                FROM blob_chunks c WHERE c.blob_id = b.id)";
        let broken = stage.test_db.texts(broken, &[]).await?;
        assert!(broken.is_empty(), "{finished:?}");
        stage
            .test_db
            .run("DELETE FROM files WHERE name = 'file'", &[])
            .await?;
        stage
            .test_db
            .run("DELETE FROM blobs WHERE size_bytes = 600000", &[])
            .await?;
        let (kept, counted) = stage.room_taken().await?;
        assert_eq!(kept, counted);
    }
    stage.close().await
}

/// The database is gone at the moment when the upload breaks off, which is likely why it does.
#[tokio::test]
async fn room_is_given_back_once_the_database_is_there_again() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pool) = with_connections(&stage, 1).await?;
    let page = db
        .page_access(&stage.member, stage.pages.root, AccessLevel::Edit)
        .await?;
    let upload = db.begin_upload(&page, name("file")?, 5).await?;
    // Every statement about it waits, until Postgres gives it up after a while, as it does on a server.
    let mut held = stage.test_db.pool().begin().await?;
    sqlx::query("LOCK TABLE blobs IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *held)
        .await?;
    sqlx::query("SET lock_timeout = '100ms'")
        .execute(&pool)
        .await?;
    drop(upload);
    let gave_up = "SELECT pid::text FROM pg_stat_activity
                    WHERE datname = current_database() AND state = 'idle' AND query LIKE 'DELETE FROM blobs%'";
    eventually(async || Ok(!stage.test_db.texts(gave_up, &[]).await?.is_empty())).await?;
    held.rollback().await?;
    eventually(async || Ok(stage.blobs("uploading").await? == 0)).await?;
    db.close().await;
    stage.close().await
}

async fn owner_of_b(stage: &Stage) -> Result<Scope> {
    scope(&stage.db, &stage.world.b.owner, stage.world.b.id).await
}

/// Its bytes are too many for one transaction, so whoever deletes it does not touch them.
#[tokio::test]
async fn a_workspace_goes_at_once_and_its_bytes_later() -> Result<()> {
    let stage = Stage::new().await?;
    let sent = content(700_000);
    stage.send(&stage.member, stage.pages.root, &sent).await?;
    let under_way = stage
        .begin(&stage.member, stage.pages.root, 700_000)
        .await?;
    // Somebody looks at every chunk. A transaction that deletes one would wait for ever.
    let mut held = stage.test_db.pool().begin().await?;
    sqlx::query("SELECT 1 FROM blob_chunks FOR UPDATE")
        .execute(&mut *held)
        .await?;
    let slug = WorkspaceSlug::try_from(stage.world.a.slug.clone())?;
    let deleted = stage.db.delete_workspace(&stage.owner, &slug);
    tokio::time::timeout(Duration::from_secs(5), deleted).await??;
    let gone = "SELECT id::text FROM workspaces WHERE slug = $1 AND deleted_at IS NULL";
    assert!(
        stage
            .test_db
            .texts(gone, &[slug.as_str()])
            .await?
            .is_empty()
    );
    assert_eq!(stage.chunks().await? + 1, 4, "with that of the fixtures");
    held.rollback().await?;

    // An upload that had begun stores nothing any more.
    let late = put(under_way.blob(), &sent).await;
    assert_eq!(refusal(late)?, Refusal::UPLOAD_ENDED);
    // Somebody else's files stay.
    let b = &stage.world.b;
    let pages = zettel_test_support::fixtures::PageWorld::create(&stage.test_db, b).await?;
    stage
        .send(&owner_of_b(&stage).await?, pages.root, &sent)
        .await?;
    // As after a restart: nobody but the database remembers.
    let db = with_one_connection(&stage).await?;
    db.clean_up().await;
    let left = "SELECT DISTINCT workspace_id::text FROM blob_chunks";
    assert_eq!(
        stage.test_db.texts(left, &[]).await?,
        [Some(b.id.0.to_string())]
    );
    assert!(
        stage
            .test_db
            .texts("SELECT blob_id::text FROM dropped_blobs", &[])
            .await?
            .is_empty()
    );
    drop(under_way);
    db.close().await;
    stage.close().await
}

/// Blobs that are gone, each with so many chunks left.
async fn gone(stage: &Stage, blobs: &str, chunks_of_each: &str) -> Result<u64> {
    let add = "WITH gone AS (
                 INSERT INTO dropped_blobs SELECT uuidv7(), uuidv7(), 1 FROM generate_series(1, $1::int)
                 RETURNING workspace_id, blob_id
               ) INSERT INTO blob_chunks
                 SELECT workspace_id, blob_id, n, 'x' FROM gone, generate_series(1, $2::int) n";
    stage.test_db.run(add, &[blobs, chunks_of_each]).await
}

/// From now on every statement that deletes chunks writes down how many it were, and then waits at the door, with
/// what it deleted not yet committed.
async fn hold_each_part(stage: &Stage) -> Result<()> {
    stage.test_db.shut_door().await?;
    let note = [
        "CREATE TABLE seen (count BIGINT)",
        "CREATE FUNCTION note() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
           INSERT INTO seen SELECT count(*) FROM gone; PERFORM wait_at_door(); RETURN NULL; END $$",
        "CREATE TRIGGER note AFTER DELETE ON blob_chunks REFERENCING OLD TABLE AS gone
           FOR EACH STATEMENT EXECUTE FUNCTION note()",
    ];
    for sql in note {
        stage.test_db.run(sql, &[]).await?;
    }
    Ok(())
}

/// Begins to delete what is gone, and gives that up while its first statement waits at the door. Postgres goes on
/// with that statement as soon as the door opens, whoever has asked for it.
async fn give_up_in_the_first_part(stage: &Stage) -> Result<()> {
    tokio::select! {
        done = stage.db.delete_dropped_chunks() => anyhow::bail!("nothing held it: {done:?}"),
        held = stage.test_db.until_at_door(1) => held,
    }
}

/// How many markers there are, and how many chunks of a blob that is gone and has no marker: nobody would ever
/// delete those.
pub(super) async fn left(stage: &Stage) -> Result<(i64, i64)> {
    let left = sqlx::query_as(
        "SELECT (SELECT count(*) FROM dropped_blobs),
                (SELECT count(*) FROM blob_chunks c
                  WHERE NOT EXISTS (SELECT 1 FROM blobs b
                                     WHERE b.workspace_id = c.workspace_id AND b.id = c.blob_id)
                    AND NOT EXISTS (SELECT 1 FROM dropped_blobs d
                                     WHERE d.workspace_id = c.workspace_id AND d.blob_id = c.blob_id))",
    );
    Ok(left.fetch_one(stage.test_db.pool()).await?)
}

/// A statement for each part, so that none takes long. More blobs and more chunks than one of them takes.
#[tokio::test]
async fn much_goes_in_parts_and_can_be_stopped() -> Result<()> {
    let stage = Stage::new().await?;
    assert_eq!(gone(&stage, "150", "10").await?, 1500);
    hold_each_part(&stage).await?;
    give_up_in_the_first_part(&stage).await?;
    stage.test_db.open_door().await?;
    // Its statement ends, and nothing comes after it.
    let parts = "SELECT count::text FROM seen";
    eventually(async || Ok(!stage.test_db.texts(parts, &[]).await?.is_empty())).await?;
    assert_eq!(stage.chunks().await?, 1500 - 256);
    assert_eq!(left(&stage).await?, (150, 0));
    assert_eq!(stage.db.delete_dropped_chunks().await?, 150);
    assert_eq!(stage.chunks().await?, 0);
    assert_eq!(left(&stage).await?, (0, 0));
    let most: i64 = sqlx::query_scalar("SELECT max(count) FROM seen")
        .fetch_one(stage.test_db.pool())
        .await?;
    assert_eq!(most, 256);
    stage.close().await
}

/// A clean-up that was given up has left its statement with Postgres, and another one begins beside it: as when a
/// server is killed and the next one starts. The second waits for the rows of the first, and finds them gone. That
/// says nothing about the chunks after them.
#[tokio::test]
async fn one_beside_one_that_was_given_up_leaves_no_chunk_without_a_marker() -> Result<()> {
    let stage = Stage::new().await?;
    // More than two statements take, so that some are left whichever of them a statement has picked.
    assert_eq!(gone(&stage, "1", "600").await?, 600);
    hold_each_part(&stage).await?;
    give_up_in_the_first_part(&stage).await?;
    let let_go = async {
        // The second has picked its rows and waits for the first, which still has them.
        stage.test_db.until_waiting(1).await?;
        stage.test_db.open_door().await
    };
    let (second, let_go) = tokio::join!(stage.db.delete_dropped_chunks(), let_go);
    let_go?;
    second?;
    assert_eq!(left(&stage).await?, (0, 0));
    assert_eq!(stage.chunks().await?, 0);
    stage.close().await
}

/// Two that both go on to their end, as two servers do for a moment when one has lost its lock.
#[tokio::test]
async fn two_at_once_leave_nothing() -> Result<()> {
    let stage = Stage::new().await?;
    assert_eq!(gone(&stage, "3", "400").await?, 1200);
    hold_each_part(&stage).await?;
    let first = async {
        let done = stage.db.delete_dropped_chunks().await;
        anyhow::Ok(done?)
    };
    let second = async {
        stage.test_db.until_at_door(1).await?;
        let let_go = async {
            stage.test_db.until_waiting(1).await?;
            stage.test_db.open_door().await
        };
        let (done, let_go) = tokio::join!(stage.db.delete_dropped_chunks(), let_go);
        let_go?;
        anyhow::Ok(done?)
    };
    let (first, second) = tokio::try_join!(first, second)?;
    assert_eq!(left(&stage).await?, (0, 0));
    assert_eq!(stage.chunks().await?, 0);
    assert_eq!(
        first + second,
        3,
        "each blob is counted by the one that saw it empty"
    );
    stage.close().await
}
