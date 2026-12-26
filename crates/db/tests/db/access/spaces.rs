//! The order of spaces.

use anyhow::{Context as _, Result};
use zettel_test_support::fixtures::Tree;

use crate::support::world;

/// Otherwise nothing could be put between two of them. A private space is not in this order.
#[tokio::test]
async fn two_team_spaces_never_have_the_same_position() -> Result<()> {
    let (test_db, world, _) = world().await?;
    let (a, b) = (Tree::new(&test_db, &world.a), Tree::new(&test_db, &world.b));
    let first = a.team_space("First").await?;
    let second = a.team_space("Second").await?;
    let private = a.private_space(&world.a.member).await?;
    let elsewhere = b.team_space("First").await?;
    let same = "UPDATE spaces s SET position = f.position FROM spaces f
                 WHERE s.id = $1 AND f.id = $2";
    for (space, is_refused) in [(second, true), (private, false), (elsewhere, false)] {
        let done = sqlx::query(same)
            .bind(space.id.0)
            .bind(first.id.0)
            .execute(test_db.pool())
            .await;
        assert_eq!(done.is_err(), is_refused, "{done:?}");
        if let Err(error) = done {
            let error = error.into_database_error().context("not from Postgres")?;
            assert_eq!(error.constraint(), Some("spaces_team_position_key"));
        }
    }
    test_db.close().await
}
