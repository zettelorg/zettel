use anyhow::Result;
use serde_json::Value;
use zettel_api::PageId;
use zettel_test_support::fixtures::AssistantWorld;
use zettel_test_support::looked_at;

use super::*;
use crate::write::tests::world;

/// The pages that each of the two conversations has a number for.
const PAGES: i32 = 20;

/// Nineteen more pages that the model was given in the first turn of the conversation `$1`.
const FIRST: &str =
    "INSERT INTO ai_sources (workspace_id, conversation_id, turn_id, page_id, number, numbered)
                     SELECT t.workspace_id, t.conversation_id, t.id, uuidv7(), n, TRUE
                       FROM ai_turns t, generate_series(2, $2::int) n WHERE t.conversation_id = $1";

/// `$2` more questions in the conversation `$1`. Each rests on every page of the first again: on half of them
/// because the model was given the page once more, on the others through the answers before.
const LATER: &str = "WITH later AS (
                       INSERT INTO ai_turns (workspace_id, id, conversation_id, question, answer, state,
                                             connection_id, origin, agreed_at, model, ended_at)
                       SELECT t.workspace_id, uuidv7(), t.conversation_id, 'And now?', 'The same.', 'done',
                              t.connection_id, t.origin, t.agreed_at, t.model, now()
                         FROM ai_turns t, generate_series(1, $2::int) WHERE t.conversation_id = $1
                       RETURNING workspace_id, conversation_id, id
                     ) INSERT INTO ai_sources (workspace_id, conversation_id, turn_id, page_id, number,
                                               from_before)
                       SELECT later.workspace_id, later.conversation_id, later.id, s.page_id, s.number,
                              s.number % 2 = 0
                         FROM later JOIN ai_sources s ON s.workspace_id = later.workspace_id
                                                     AND s.conversation_id = later.conversation_id";

/// Two people have a conversation each, about as many pages. One of them has two thousand questions after the
/// first, and the next question is not to keep the workspace waiting for longer because of them.
#[tokio::test]
async fn the_numbers_of_a_long_conversation_are_read_as_those_of_a_short_one() -> Result<()> {
    let (test_db, world, db) = world().await?;
    AssistantWorld::create(&test_db, &world.a).await?;
    let mut talks = Vec::new();
    for (person, later) in [(&world.a.member, 0), (&world.a.admin, 2000)] {
        let page = PageId::generate();
        let talk = AssistantWorld::talk(&test_db, &world.a, person, page).await?;
        let first = sqlx::query(FIRST).bind(talk.0).bind(PAGES);
        first.execute(&db.pool).await?;
        let more = sqlx::query(LATER).bind(talk.0).bind(later);
        let rows = more.execute(&db.pool).await?.rows_affected();
        assert_eq!(rows, u64::try_from(later * PAGES)?);
        talks.push(talk);
    }
    sqlx::raw_sql("ANALYZE ai_turns, ai_sources")
        .execute(&db.pool)
        .await?;
    let (mut work, mut found) = (Vec::new(), Vec::new());
    for talk in talks {
        let sql = concat!("EXPLAIN (ANALYZE, FORMAT JSON) ", numbers!());
        let plan = sqlx::query_as::<_, (Value,)>(sql);
        let plan = plan.bind(world.a.id.0).bind(talk.0);
        let (plan,) = plan.fetch_one(&db.pool).await?;
        work.push(looked_at(&plan[0]["Plan"]));
        let numbers = sqlx::query_as::<_, (Uuid, i32)>(numbers!());
        let numbers = numbers.bind(world.a.id.0).bind(talk.0);
        found.push(numbers.fetch_all(&db.pool).await?.len());
    }
    // Each page is looked at once or twice, and nothing else is: the other rows of the long conversation are
    // forty thousand. The number is a real one, and not one of a plan that this does not understand.
    let pages = f64::from(PAGES);
    assert!(
        work.iter().all(|it| (pages..=2.0 * pages).contains(it)),
        "{work:?}"
    );
    assert_eq!(work[0], work[1]);
    assert_eq!(found, [usize::try_from(PAGES)?; 2]);
    test_db.close().await
}
