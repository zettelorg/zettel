//! In which order whoever deletes the bytes of blobs that are gone takes the rows. Two that take them in one order
//! never wait for each other, and Postgres has to end neither of them.

use std::time::Duration;

use anyhow::Result;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use zettel_db::Db;

use super::clean_up::left;
use super::support::Stage;
use crate::support::eventually;

/// Blobs that are gone, each with so many chunks left, stored from the last key to the first. So whoever reads a
/// table as it lies comes to its rows the other way round than whoever goes by their keys.
async fn gone_backwards(stage: &Stage, blobs: &str, chunks_of_each: &str) -> Result<u64> {
    let add = "WITH new AS MATERIALIZED (
                 SELECT uuidv7() AS workspace_id, uuidv7() AS blob_id FROM generate_series(1, $1::int)
               ), gone AS (
                 INSERT INTO dropped_blobs SELECT workspace_id, blob_id, 1 FROM new ORDER BY workspace_id DESC
               ) INSERT INTO blob_chunks
                 SELECT workspace_id, blob_id, n, 'x' FROM new, generate_series(1, $2::int) n
                  ORDER BY workspace_id DESC, n DESC";
    stage.test_db.run(add, &[blobs, chunks_of_each]).await
}

/// A server whose Postgres has these settings on every connection.
async fn with_settings(stage: &Stage, settings: &[(&str, &str)]) -> Result<Db> {
    let options: PgConnectOptions = stage.test_db.url().parse()?;
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .acquire_timeout(Duration::from_secs(3))
        .connect_with(options.options(settings.iter().copied()))
        .await?;
    Ok(Db::from_pool(pool))
}

/// Takes the first chunk of the blobs that are gone, counted by the key.
const TAKE_FIRST_CHUNK: &str = "SELECT 1 FROM blob_chunks
      WHERE (workspace_id, blob_id, seq) = (
              SELECT c.workspace_id, c.blob_id, c.seq FROM blob_chunks c JOIN dropped_blobs USING (workspace_id, blob_id)
               ORDER BY 1, 2, 3 LIMIT 1)
        FOR UPDATE";

/// Takes the sixth.
const TAKE_SIXTH_CHUNK: &str = "SELECT 1 FROM blob_chunks
      WHERE (workspace_id, blob_id, seq) = (
              SELECT c.workspace_id, c.blob_id, c.seq FROM blob_chunks c JOIN dropped_blobs USING (workspace_id, blob_id)
               ORDER BY 1, 2, 3 OFFSET 5 LIMIT 1)
        FOR UPDATE";

/// The places, by the key, of the chunks of those blobs that nobody has taken.
const FREE_CHUNKS: &str = "WITH free AS MATERIALIZED (
       SELECT workspace_id, blob_id, seq FROM blob_chunks FOR UPDATE SKIP LOCKED
     ) SELECT string_agg(place::text, ' ' ORDER BY place)
         FROM (SELECT c.workspace_id, c.blob_id, c.seq,
                      row_number() OVER (ORDER BY c.workspace_id, c.blob_id, c.seq) AS place
                 FROM blob_chunks c JOIN dropped_blobs USING (workspace_id, blob_id)) placed
         JOIN free USING (workspace_id, blob_id, seq)";

/// Takes the fifth blob of the list of those that are gone.
const TAKE_FIFTH_BLOB: &str = "SELECT 1 FROM dropped_blobs
      WHERE (workspace_id, blob_id) = (SELECT workspace_id, blob_id FROM dropped_blobs ORDER BY 1, 2 OFFSET 4 LIMIT 1)
        FOR UPDATE";

/// The places on that list of the blobs that nobody has taken.
const FREE_BLOBS: &str = "WITH free AS MATERIALIZED (
       SELECT workspace_id, blob_id FROM dropped_blobs FOR UPDATE SKIP LOCKED
     ) SELECT string_agg(place::text, ' ' ORDER BY place)
         FROM (SELECT workspace_id, blob_id, row_number() OVER (ORDER BY workspace_id, blob_id) AS place
                 FROM dropped_blobs) placed
         JOIN free USING (workspace_id, blob_id)";

/// Somebody has one row (`take`). Cleans up, and returns what the clean-up says, and which rows nobody had
/// (`free`) at the moment at which it waited for that one.
async fn free_beside_one_that_waits(
    stage: &Stage,
    db: &Db,
    take: &'static str,
    free: &'static str,
) -> Result<(u64, Vec<Option<String>>)> {
    let mut taken = stage.test_db.pool().begin().await?;
    sqlx::query(take).execute(&mut *taken).await?;
    let look = async {
        stage.test_db.until_waiting(1).await?;
        let free = stage.test_db.texts(free, &[]).await?;
        taken.rollback().await?;
        anyhow::Ok(free)
    };
    let (done, free) = tokio::join!(db.delete_dropped_chunks(), look);
    Ok((done?, free?))
}

/// Chunks are taken in the order of their keys, from one blob to the next and inside each. Whoever waits for one
/// has those before it and none after it, so of two that want the same chunks, the second waits at the first of
/// them with nothing that the other comes to. That is so whichever way Postgres reads the table.
#[tokio::test]
async fn chunks_are_taken_in_the_order_of_their_keys() -> Result<()> {
    let stage = Stage::new().await?;
    // It finds the chunks of a blob as they lie, which here is from the last to the first.
    let no_index = [("enable_indexscan", "off"), ("enable_indexonlyscan", "off")];
    let reads_as_they_lie = with_settings(&stage, &no_index).await?;
    for db in [&stage.db, &reads_as_they_lie] {
        assert_eq!(gone_backwards(&stage, "3", "4").await?, 12);
        let (done, free) =
            free_beside_one_that_waits(&stage, db, TAKE_SIXTH_CHUNK, FREE_CHUNKS).await?;
        // The second chunk of the second blob.
        let after = Some("7 8 9 10 11 12".to_owned());
        assert_eq!(
            free,
            [after],
            "it has the five before that one, and none after it"
        );
        assert_eq!(done, 3);
        assert_eq!(left(&stage).await?, (0, 0));
    }
    reads_as_they_lie.close().await;
    stage.close().await
}

/// And so are the blobs that come off the list.
#[tokio::test]
async fn blobs_come_off_the_list_in_the_order_of_their_keys() -> Result<()> {
    let stage = Stage::new().await?;
    assert_eq!(gone_backwards(&stage, "9", "0").await?, 0);
    let (done, free) =
        free_beside_one_that_waits(&stage, &stage.db, TAKE_FIFTH_BLOB, FREE_BLOBS).await?;
    assert_eq!(free, [Some("6 7 8 9".to_owned())]);
    assert_eq!(done, 9);
    assert_eq!(left(&stage).await?, (0, 0));
    stage.close().await
}

/// From now on whoever deletes a row of this table waits at the door with it, and with all that it has taken by
/// then.
async fn hold_each_row(stage: &Stage, hold: &'static str) -> Result<()> {
    stage.test_db.shut_door().await?;
    let wait = "CREATE FUNCTION wait_with_it() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
                  PERFORM wait_at_door(); RETURN OLD; END $$";
    for sql in [wait, hold] {
        stage.test_db.run(sql, &[]).await?;
    }
    Ok(())
}

const HOLD_EACH_CHUNK: &str = "CREATE TRIGGER wait_with_it BEFORE DELETE ON blob_chunks
    FOR EACH ROW EXECUTE FUNCTION wait_with_it()";

const HOLD_EACH_BLOB: &str = "CREATE TRIGGER wait_with_it BEFORE DELETE ON dropped_blobs
    FOR EACH ROW EXECUTE FUNCTION wait_with_it()";

/// Cleans up, and returns which rows nobody had (`free`) at the moment at which the first of them was deleted.
async fn free_at_the_first_that_goes(
    stage: &Stage,
    free: &'static str,
) -> Result<Vec<Option<String>>> {
    let look = async {
        stage.test_db.until_at_door(1).await?;
        let free = stage.test_db.texts(free, &[]).await?;
        stage.test_db.open_door().await?;
        anyhow::Ok(free)
    };
    let (done, free) = tokio::join!(stage.db.delete_dropped_chunks(), look);
    done?;
    free
}

/// All the rows of a statement are taken before one of them is deleted: the order of taking is the only one there
/// is, and the plan by which Postgres deletes them afterwards has no say in it.
#[tokio::test]
async fn all_is_taken_before_any_of_it_is_deleted() -> Result<()> {
    let stage = Stage::new().await?;
    assert_eq!(gone_backwards(&stage, "3", "4").await?, 12);
    hold_each_row(&stage, HOLD_EACH_CHUNK).await?;
    assert_eq!(
        free_at_the_first_that_goes(&stage, FREE_CHUNKS).await?,
        [None]
    );
    stage.close().await?;

    let stage = Stage::new().await?;
    assert_eq!(gone_backwards(&stage, "9", "0").await?, 0);
    hold_each_row(&stage, HOLD_EACH_BLOB).await?;
    assert_eq!(
        free_at_the_first_that_goes(&stage, FREE_BLOBS).await?,
        [None]
    );
    assert_eq!(left(&stage).await?, (0, 0));
    stage.close().await
}

/// Two at once, for whose statements Postgres has made different plans, as it does by itself: it plans a
/// statement for what it is given, and after five times on a connection it may keep one plan for whatever comes.
/// One plan comes to the chunks as they lie in the table, the other as their keys fall into a hash table. When
/// each took its chunks as its plan came to them, each had one that the other came to later, and Postgres ended
/// one of the two: "deadlock detected".
#[tokio::test]
async fn two_at_once_with_different_plans_do_not_wait_for_each_other() -> Result<()> {
    let stage = Stage::new().await?;
    assert_eq!(gone_backwards(&stage, "3", "100").await?, 300);
    hold_each_row(&stage, HOLD_EACH_CHUNK).await?;
    let kept = with_settings(&stage, &[("plan_cache_mode", "force_generic_plan")]).await?;
    let new = with_settings(&stage, &[("plan_cache_mode", "force_custom_plan")]).await?;
    let let_go = async {
        // Both have begun: each is at the door with a chunk, or one of them waits behind the other.
        let both = async || {
            let (at_door, behind) = (stage.test_db.at_the_door(), stage.test_db.at_a_lock());
            Ok(at_door.await? + behind.await? == 2)
        };
        eventually(both).await?;
        stage.test_db.open_door().await
    };
    let (first, second, let_go) = tokio::join!(
        kept.delete_dropped_chunks(),
        new.delete_dropped_chunks(),
        let_go
    );
    let_go?;
    assert_eq!(first? + second?, 3);
    assert_eq!(left(&stage).await?, (0, 0));
    assert_eq!(stage.chunks().await?, 0);
    kept.close().await;
    new.close().await;
    stage.close().await
}

/// Something else takes chunks in another order, as the statement of an older server does that Postgres still
/// runs. Each then has a chunk that the other waits for, Postgres ends one of them, and if that is the clean-up,
/// it does its part again.
#[tokio::test]
async fn beside_one_that_takes_chunks_in_another_order_it_is_done_again() -> Result<()> {
    let stage = Stage::new().await?;
    assert_eq!(gone_backwards(&stage, "3", "4").await?, 12);
    let mut other = stage.test_db.pool().begin().await?;
    sqlx::query(TAKE_SIXTH_CHUNK).execute(&mut *other).await?;
    let go_back = async {
        // The clean-up has the first five and waits for the sixth.
        stage.test_db.until_waiting(1).await?;
        // Postgres ends whichever of the two it looks at first, which is the one that has waited longer. If it
        // is this one after all, the clean-up was in nobody's way, and that is no fault either.
        let _ended_or_not = sqlx::query(TAKE_FIRST_CHUNK).execute(&mut *other).await;
        other.rollback().await?;
        anyhow::Ok(())
    };
    let (done, went_back) = tokio::join!(stage.db.delete_dropped_chunks(), go_back);
    went_back?;
    assert_eq!(done?, 3);
    assert_eq!(left(&stage).await?, (0, 0));
    assert_eq!(stage.chunks().await?, 0);
    stage.close().await
}
