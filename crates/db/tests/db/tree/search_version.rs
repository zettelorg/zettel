//! The marker that tells a search index that what it holds of a page is old.

use anyhow::Result;
use sqlx::PgPool;
use uuid::Uuid;
use zettel_test_support::fixtures::PageWorld;

use crate::support::world;

/// To another space with its own list, which therefore stays the same. Search has a filter for the space.
const INTO_THE_GARDEN: &str =
    "WITH place AS (SELECT id FROM spaces WHERE name = 'Garden'), list AS (
     UPDATE access_lists SET space_id = (SELECT id FROM place) WHERE page_id = $1
   ) UPDATE pages SET space_id = (SELECT id FROM place), parent_id = NULL WHERE id = $1";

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
        (
            "UPDATE pages SET other_names = ARRAY['Log'] WHERE id = $1",
            true,
        ),
        ("UPDATE pages SET created_by = NULL WHERE id = $1", true),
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
            "UPDATE pages SET title = title, icon = icon, other_names = other_names WHERE id = $1",
            false,
        ),
        ("UPDATE pages SET position = 'a5' WHERE id = $1", false),
    ] {
        let before = version(pool, page).await?;
        let done = sqlx::query(sql).bind(page).execute(pool).await?;
        assert_eq!(done.rows_affected(), 1, "{sql}");
        assert_eq!(version(pool, page).await? != before, changes, "{sql}");
    }

    // To the top of the space that it is in. What is above a page answers a search as well.
    let child = pages.child.0;
    let before = version(pool, child).await?;
    let up = "UPDATE pages SET parent_id = NULL, position = 'zz' WHERE id = $1";
    sqlx::query(up).bind(child).execute(pool).await?;
    assert_ne!(version(pool, child).await?, before);

    let restricted = pages.restricted.0;
    let list = "SELECT access_list_id FROM pages WHERE id = $1";
    let list = async || {
        let list = sqlx::query_scalar::<_, Uuid>(list).bind(restricted);
        anyhow::Ok(list.fetch_one(pool).await?)
    };
    let before = (version(pool, restricted).await?, list().await?);
    sqlx::query(INTO_THE_GARDEN)
        .bind(restricted)
        .execute(pool)
        .await?;
    assert_ne!(version(pool, restricted).await?, before.0);
    assert_eq!(list().await?, before.1);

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

#[tokio::test]
async fn a_page_has_ten_other_names_at_most() -> Result<()> {
    let (test_db, world, _) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let several = |count, length| vec![Some("é".repeat(length)); count];
    for (names, is_stored) in [
        (several(0, 0), true),
        (several(10, 200), true),
        (several(10, 201), false),
        (several(11, 1), false),
        (vec![None], false),
    ] {
        let write = sqlx::query("UPDATE pages SET other_names = $2 WHERE id = $1");
        let write = write.bind(pages.root.0).bind(&names);
        let written = write.execute(test_db.pool()).await;
        assert_eq!(written.is_ok(), is_stored, "{}: {written:?}", names.len());
    }
    test_db.close().await
}
