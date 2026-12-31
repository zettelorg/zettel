use anyhow::Result;
use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{ThreadId, WorkspaceId};

use super::{KEPT_OF_ONE, TOO_MANY_OF_ONE};
use crate::inbox::KEPT;
use crate::write::tests::world;

/// So many people whom nobody knows, each with notifications of one writer, and with more of others, each of
/// a writer of its own, all of one thread that is there. Returns that writer and the people. No key is looked
/// at while this is written: the people and their pages are not there.
async fn told(
    tx: &mut PgConnection,
    workspace: Uuid,
    (people, of_one, of_others): (i32, i32, i32),
) -> Result<(Uuid, Vec<Uuid>)> {
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *tx)
        .await?;
    let writer = Uuid::now_v7();
    let thread = thread(tx, workspace, "page").await?;
    let people: Vec<Uuid> = sqlx::query_scalar(
        "WITH told AS (
           INSERT INTO notifications (workspace_id, id, user_id, kind, page_id, thread_id, comment_id, actor_id)
           SELECT $1, uuidv7(), person.id, 'reply', person.page, $6, gen_random_uuid(),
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
    .bind(thread)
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

/// A thread on a page that nobody knows, about `anchor`. Call it where no key is looked at.
async fn thread(tx: &mut PgConnection, workspace: Uuid, anchor: &str) -> Result<Uuid> {
    let made = sqlx::query_scalar(
        "INSERT INTO comment_threads (workspace_id, id, page_id, anchor, created_by)
         VALUES ($1, uuidv7(), gen_random_uuid(), $2, gen_random_uuid()) RETURNING id",
    );
    Ok(made.bind(workspace).bind(anchor).fetch_one(tx).await?)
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

/// **What is told of a thread that is not there is in nobody's inbox.** It is not one of the notifications
/// that a person keeps of its writer, so nothing goes because of it, and it does not go itself. Once its
/// thread is there, the inbox is as after any other comment.
#[tokio::test]
async fn what_is_told_of_a_thread_that_is_not_there_takes_nothing_out_of_an_inbox() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let workspace = world.a.id.0;
    let mut tx = db.pool.begin().await?;
    let kept = i32::try_from(KEPT_OF_ONE)?;
    let (writer, people) = told(&mut tx, workspace, (1, kept, 0)).await?;
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *tx)
        .await?;
    let placing = thread(&mut tx, workspace, "placing").await?;
    sqlx::query(
        "INSERT INTO notifications (workspace_id, id, user_id, kind, page_id, thread_id, comment_id, actor_id)
         VALUES ($1, uuidv7(), $2, 'reply', gen_random_uuid(), $3, gen_random_uuid(), $4)",
    )
    .bind(workspace)
    .bind(people[0])
    .bind(placing)
    .bind(writer)
    .execute(&mut *tx)
    .await?;
    let thin = || {
        sqlx::query(TOO_MANY_OF_ONE)
            .bind(workspace)
            .bind(&people)
            .bind(writer)
            .bind(i64::from(KEPT_OF_ONE))
    };
    assert_eq!(thin().execute(&mut *tx).await?.rows_affected(), 0);
    let of_writer = "SELECT count(*) FROM notifications WHERE actor_id = $1";
    let count = sqlx::query_scalar(of_writer).bind(writer);
    let count: i64 = count.fetch_one(&mut *tx).await?;
    assert_eq!(count, i64::from(KEPT_OF_ONE) + 1);
    tx.commit().await?;

    // Nothing goes while it is not there, whoever asks.
    let at = (WorkspaceId(workspace), ThreadId(placing));
    db.thin_told_of(at).await?;
    let count = sqlx::query_scalar(of_writer).bind(writer);
    let count: i64 = count.fetch_one(&db.pool).await?;
    assert_eq!(count, i64::from(KEPT_OF_ONE) + 1);

    // Its words are marked: the oldest of this writer goes, and what was told of the thread stays.
    sqlx::query(
        "UPDATE comment_threads SET anchor = 'text', marked_generation = 1, marked_seq = 1 WHERE id = $1",
    )
    .bind(placing)
    .execute(&db.pool)
    .await?;
    db.thin_told_of(at).await?;
    let left = "SELECT count(*), count(*) FILTER (WHERE thread_id = $2) FROM notifications WHERE actor_id = $1";
    let left = sqlx::query_as(left).bind(writer).bind(placing);
    let left: (i64, i64) = left.fetch_one(&db.pool).await?;
    assert_eq!(left, (i64::from(KEPT_OF_ONE), 1));
    test_db.close().await
}

/// **What is told without a thread is in its inbox like everything else.** A mention in the text of a page is
/// about no thread that could be there or not. While it stands there it is one of those that a person keeps of its writer, and of
/// those that an inbox holds, and goes when they are too many: here three of one writer at once, and then
/// with the hour what an inbox holds too much.
#[tokio::test]
async fn what_is_told_without_a_thread_is_kept_and_thinned_like_the_rest() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let workspace = world.a.id.0;
    let (person, writer) = (Uuid::now_v7(), Uuid::now_v7());
    let mut tx = db.pool.begin().await?;
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *tx)
        .await?;
    // Of one writer three more than a person keeps of one, and then of others as many as an inbox holds.
    sqlx::query(
        "WITH stands AS (
           INSERT INTO page_mentions (workspace_id, page_id, mention_id, user_id, state, author_id)
           SELECT $1, gen_random_uuid(), nth::text, $2, 'told', CASE WHEN nth <= $4 THEN $3 ELSE gen_random_uuid() END
             FROM generate_series(1, $4 + $5) nth
           RETURNING *
         ) INSERT INTO notifications (workspace_id, id, user_id, kind, page_id, mention_id, actor_id)
           SELECT $1, uuidv7(), $2, 'page_mention', page_id, mention_id, author_id FROM stands
            ORDER BY mention_id::int",
    )
    .bind(workspace)
    .bind(person)
    .bind(writer)
    .bind(i32::try_from(KEPT_OF_ONE)? + 3)
    .bind(i32::try_from(KEPT)?)
    .execute(&mut *tx)
    .await?;
    let gone = sqlx::query(TOO_MANY_OF_ONE)
        .bind(workspace)
        .bind(vec![person])
        .bind(writer)
        .bind(i64::from(KEPT_OF_ONE))
        .execute(&mut *tx)
        .await?;
    assert_eq!(gone.rows_affected(), 3);
    tx.commit().await?;

    assert_eq!(db.thin_inboxes().await?, u64::from(KEPT_OF_ONE));
    assert_eq!(db.thin_inboxes().await?, 0);
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM notifications WHERE user_id = $1")
        .bind(person)
        .fetch_one(&db.pool)
        .await?;
    assert_eq!(left, i64::from(KEPT));
    test_db.close().await
}
