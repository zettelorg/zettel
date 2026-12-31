//! How much Postgres reads for a database of ten thousand rows, beside twice as many pages that have a value of one of its
//! columns too. Not how long it takes, which depends on the machine: that is printed.

use std::time::Instant;

use anyhow::{Result, ensure};
use serde_json::json;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use zettel_api::AccessLevel;
use zettel_db::Db;

use crate::properties::Stage;
use crate::support::scope;

const ROWS: i32 = 10_000;

/// What one row may cost, whatever is asked: itself and its three values, each in the table and in an index, twice, and the
/// pages and values that are shown.
const FOR_EACH: i64 = 14;

async fn read(pool: &PgPool) -> Result<i64> {
    sqlx::query("SELECT pg_stat_force_next_flush()")
        .execute(pool)
        .await?;
    let read = sqlx::query_scalar(
        "SELECT (SELECT sum(seq_tup_read) FROM pg_stat_user_tables
                  WHERE relname IN ('pages', 'property_values'))::bigint
              + (SELECT sum(idx_tup_read) FROM pg_stat_user_indexes
                  WHERE relname IN ('pages', 'property_values'))::bigint",
    );
    Ok(read.fetch_one(pool).await?)
}

#[tokio::test]
async fn ten_thousand_rows_are_read_once_for_a_question() -> Result<()> {
    let stage = Stage::new().await?;
    let made = &stage.made;
    let ids = [
        stage.world.a.id.0,
        made.tasks.0,
        made.beds.0,
        made.notes.0,
        made.estimate.0,
        made.priority.0,
        made.high.0,
        stage.pages.root.0,
    ];
    let ids = ids.map(|id| id.to_string());
    let ids = ids.each_ref().map(String::as_str);
    for (below, position, count, all) in [("$2", "f", ROWS, true), ("$8", "f", 2 * ROWS, false)] {
        let count = count.to_string();
        let mut values = ids.to_vec();
        values.extend([below, position, &count, if all { "true" } else { "false" }]);
        stage.test_db.run(FILL, &values).await?;
    }
    stage
        .test_db
        .run("ANALYZE pages, property_values", &[])
        .await?;
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&stage.test_db.url())
        .await?;
    let db = Db::from_pool(pool.clone());
    let a = &stage.world.a;
    let member = scope(&db, &a.member, a.id).await?;
    let page = db
        .page_access(&member, made.tasks, AccessLevel::View)
        .await?;
    for (what, body) in [
        ("by hand", json!({})),
        (
            "sorted by a text",
            json!({ "sorts": [{ "property": "Remarks" }] }),
        ),
        (
            "sorted by the title",
            json!({ "sorts": [{ "field": "title" }] }),
        ),
        (
            "filtered",
            json!({
                "filters": [
                    { "property": "Estimate", "is": "above", "value": 5000 },
                    { "property": "Remarks", "is": "contains", "value": "7" },
                ],
                "sorts": [{ "property": "Estimate", "direction": "descending" }],
            }),
        ),
        (
            "a board",
            json!({ "group_by": "Priority", "sorts": [{ "property": "Estimate" }] }),
        ),
    ] {
        let asked = serde_json::from_value(body)?;
        let (before, began) = (read(&pool).await?, Instant::now());
        let rows = db.search_rows(&page, &asked).await?;
        let took = began.elapsed();
        let cost = read(&pool).await? - before;
        println!(
            "{what}: {} of {} rows in {took:?}, {cost} read",
            rows.items.len(),
            rows.count
        );
        ensure!(rows.count > 1_000, "{what}: {}", rows.count);
        ensure!(cost < FOR_EACH * i64::from(ROWS), "{what}: {cost}");
    }
    db.close().await;
    stage.end().await
}

/// Pages below one, each with a value of the priority of the workspace, and rows with a text and a number as well.
const FILL: &str = "WITH made AS (
       INSERT INTO pages (workspace_id, id, space_id, parent_id, position, access_list_id, title)
       SELECT $1::uuid, uuidv7(), p.space_id, p.id, $10 || lpad(i::text, 6, '0'), p.access_list_id, 'Row ' || i
         FROM pages p, generate_series(1, $11::int) i
        WHERE p.id = CASE $9 WHEN '$2' THEN $2 ELSE $8 END::uuid
       RETURNING id, substr(position, 2)::int AS n
     )
     INSERT INTO property_values (workspace_id, page_id, property_id, slot, type, text_value, number_value, option_id)
     SELECT $1::uuid, id, $4::uuid, '00000000-0000-0000-0000-000000000000'::uuid, 'text', 'Remark ' || n, NULL::float8, NULL::uuid
       FROM made WHERE $12::bool
     UNION ALL SELECT $1::uuid, id, $5::uuid, '00000000-0000-0000-0000-000000000000'::uuid, 'number', NULL, n, NULL
       FROM made WHERE $12::bool AND $3::uuid IS NOT NULL
     UNION ALL SELECT $1::uuid, id, $6::uuid, '00000000-0000-0000-0000-000000000000'::uuid, 'select', NULL, NULL, $7::uuid FROM made";
