//! The marker that tells a search index that what it holds of a page is old.

use anyhow::Result;
use sqlx::PgPool;
use uuid::Uuid;
use zettel_test_support::fixtures::PageWorld;

use crate::support::world;

async fn version(pool: &PgPool, page: Uuid) -> Result<Uuid> {
    let version = sqlx::query_scalar("SELECT search_version FROM pages WHERE id = $1");
    Ok(version.bind(page).fetch_one(pool).await?)
}

#[tokio::test]
async fn it_changes_with_what_search_shows_or_asks_about_and_with_nothing_else() -> Result<()> {
    let (test_db, world, _) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let (pool, page) = (test_db.pool(), pages.diary.0);
    for (sql, changes) in [
        ("UPDATE pages SET title = 'New' WHERE id = $1", true),
        ("UPDATE pages SET icon = '\u{1f41f}' WHERE id = $1", true),
        ("UPDATE pages SET icon = NULL WHERE id = $1", true),
        // What an edited text does.
        ("UPDATE pages SET updated_at = now() WHERE id = $1", true),
        (
            "UPDATE pages SET trashed_at = now(), trash_root_id = id WHERE id = $1",
            true,
        ),
        (
            "UPDATE pages SET trashed_at = NULL, trash_root_id = NULL WHERE id = $1",
            true,
        ),
        // Into the space `Garden`, with its list.
        (
            "UPDATE pages p SET space_id = l.space_id, access_list_id = l.id
               FROM access_lists l JOIN spaces s ON s.id = l.space_id
              WHERE p.id = $1 AND s.name = 'Garden'",
            true,
        ),
        (
            "UPDATE pages SET title = title, icon = icon WHERE id = $1",
            false,
        ),
        ("UPDATE pages SET position = 'a5' WHERE id = $1", false),
        ("UPDATE pages SET created_by = NULL WHERE id = $1", false),
    ] {
        let before = version(pool, page).await?;
        let done = sqlx::query(sql).bind(page).execute(pool).await?;
        assert_eq!(done.rows_affected(), 1, "{sql}");
        assert_eq!(version(pool, page).await? != before, changes, "{sql}");
    }

    let versions: Vec<Uuid> = sqlx::query_scalar("SELECT DISTINCT search_version FROM pages")
        .fetch_all(pool)
        .await?;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM pages")
        .fetch_one(pool)
        .await?;
    assert_eq!(
        i64::try_from(versions.len())?,
        count,
        "each page has its own"
    );
    test_db.close().await
}
