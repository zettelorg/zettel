use anyhow::Result;
use sqlx::PgConnection;
use uuid::Uuid;

use super::{KEPT_OF_ONE, TOO_MANY_OF_ONE};
use crate::write::tests::world;

/// So many people whom nobody knows, each with notifications of one writer, and with more of others, each of
/// a writer of its own. Returns that writer and the people. No key is looked at while this is written: the
/// people and their pages are not there.
async fn told(
    tx: &mut PgConnection,
    workspace: Uuid,
    (people, of_one, of_others): (i32, i32, i32),
) -> Result<(Uuid, Vec<Uuid>)> {
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *tx)
        .await?;
    let writer = Uuid::now_v7();
    let people: Vec<Uuid> = sqlx::query_scalar(
        "WITH told AS (
           INSERT INTO notifications (workspace_id, id, user_id, kind, page_id, thread_id, comment_id, actor_id)
           SELECT $1, uuidv7(), person.id, 'reply', person.page, gen_random_uuid(), gen_random_uuid(),
                  CASE WHEN nth <= $4 THEN $2 ELSE gen_random_uuid() END
             FROM (SELECT gen_random_uuid() AS id, gen_random_uuid() AS page
                     FROM generate_series(1, $3)) person
            CROSS JOIN generate_series(1, $4 + $5) nth
           RETURNING user_id
         ) SELECT DISTINCT user_id FROM told",
    )
    .bind(workspace)
    .bind(writer)
    .bind(people)
    .bind(of_one)
    .bind(of_others)
    .fetch_all(&mut *tx)
    .await?;
    sqlx::query("SET LOCAL session_replication_role = origin")
        .execute(&mut *tx)
        .await?;
    sqlx::query("ANALYZE notifications")
        .execute(&mut *tx)
        .await?;
    Ok((writer, people))
}

/// How often an index of the table of notifications was searched in this transaction so far.
async fn searches(tx: &mut PgConnection) -> Result<i64> {
    let searches = sqlx::query_scalar(
        "SELECT idx_scan FROM pg_stat_xact_user_tables WHERE relname = 'notifications'",
    );
    Ok(searches.fetch_one(tx).await?)
}

/// **What a comment costs under the lock of the workspace grows with the people whom it tells, and not with
/// what its writer told them before.** Each of them has more than the share of one writer here, and four
/// times as much of other writers, without which the planner makes no difference. The statement that takes
/// the rest away runs as Postgres plans it without knowing the people, which it does by itself once a
/// statement has run a few times: it looks for the first notification to go once for each person, and for
/// what goes once more. Planned the other way round it looked 111 times for each. What is counted is
/// searches of an index, not time.
#[tokio::test]
async fn the_share_of_one_writer_is_looked_for_once_for_each_person() -> Result<()> {
    const PEOPLE: i32 = 40;
    const TOO_MANY: i32 = 10;
    let (test_db, world, db) = world().await?;
    let mut tx = db.pool.begin().await?;
    let of_one = i32::try_from(KEPT_OF_ONE)? + TOO_MANY;
    let (writer, people) = told(&mut tx, world.a.id.0, (PEOPLE, of_one, 400)).await?;
    sqlx::query("SET LOCAL plan_cache_mode = force_generic_plan")
        .execute(&mut *tx)
        .await?;

    let before = searches(&mut tx).await?;
    let gone = sqlx::query(TOO_MANY_OF_ONE)
        .bind(world.a.id.0)
        .bind(&people)
        .bind(writer)
        .bind(i64::from(KEPT_OF_ONE))
        .execute(&mut *tx)
        .await?;
    let searched = searches(&mut tx).await? - before;
    assert_eq!(gone.rows_affected(), u64::try_from(PEOPLE * TOO_MANY)?);
    let people = i64::from(PEOPLE);
    // The number is a real one: there is no way to find them with fewer.
    assert!((people..=2 * people).contains(&searched), "{searched}");
    tx.rollback().await?;
    test_db.close().await
}
