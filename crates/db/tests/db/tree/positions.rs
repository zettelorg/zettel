//! Positions, as Postgres sees them.

use anyhow::Result;
use zettel_api::Position;
use zettel_db::tree::position::{between, sequence};
use zettel_test_support::TestDb;

/// Sorted by the column's own collation: another one would put `a` before `B`.
#[tokio::test]
async fn postgres_sorts_positions_the_way_rust_does() -> Result<()> {
    let db = TestDb::new().await?;
    let mut positions = sequence(200)?;
    for _ in 0..100 {
        positions.insert(0, between(None, positions.first())?);
    }
    for index in (0..positions.len() - 1).rev() {
        let middle = between(positions.get(index), positions.get(index + 1))?;
        positions.insert(index + 1, middle);
    }
    assert!(positions.is_sorted());
    let expected: Vec<&str> = positions.iter().map(Position::as_str).collect();
    let mut shuffled = expected.clone();
    shuffled.sort_by_key(|text| text.bytes().rev().collect::<Vec<_>>());
    assert_ne!(shuffled, expected);

    let sorted: Vec<String> = sqlx::query_scalar(
        "WITH stored AS (SELECT position FROM pages UNION ALL SELECT unnest($1::text[]))
         SELECT position FROM stored ORDER BY position",
    )
    .bind(shuffled)
    .fetch_all(db.pool())
    .await?;
    assert_eq!(sorted, expected);
    // The default collation of the test's Postgres may happen to sort like this one.
    let otherwise: Vec<String> = sqlx::query_scalar(
        "SELECT table_name::text FROM information_schema.columns
          WHERE table_schema = 'public' AND column_name = 'position'
            AND collation_name IS DISTINCT FROM 'C'",
    )
    .fetch_all(db.pool())
    .await?;
    assert_eq!(otherwise, [""; 0], "position without COLLATE \"C\"");
    db.close().await
}
