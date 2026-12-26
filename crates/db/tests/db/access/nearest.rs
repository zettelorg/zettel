//! Postgres refuses to store a page that has not the nearest list on its way up. Each statement here
//! is a mistake that some code could make, in a transaction of its own.

use anyhow::{Context as _, Result};
use zettel_test_support::fixtures::PageWorld;

use crate::support::world;

/// `Notes for Gus` extends the list of the team space, and `Salaries` stands alone. Both are below `Plan`.
const MISTAKES: [(&str, &str); 12] = [
    (
        "a page keeps the list of the space below a restricted one",
        "INSERT INTO pages (workspace_id, id, space_id, parent_id, position, access_list_id)
         SELECT p.workspace_id, uuidv7(), p.space_id, p.id, 'a9', d.id
           FROM pages p JOIN access_lists d ON d.space_id = p.space_id AND d.page_id IS NULL
          WHERE p.title = 'Salaries'",
    ),
    (
        "a page moves and keeps the list it had",
        "UPDATE pages SET parent_id = (SELECT id FROM pages WHERE title = 'Salaries'), position = 'a9'
          WHERE title = 'Old plan'",
    ),
    (
        "a page moves out of a restricted one and keeps the list",
        "WITH below AS (
           INSERT INTO pages (workspace_id, id, space_id, position, access_list_id)
           SELECT workspace_id, uuidv7(), space_id, 'a9', access_list_id
             FROM pages WHERE title = 'Salaries' RETURNING id
         ) SELECT * FROM below",
    ),
    (
        "a page gets the list of a sibling",
        "UPDATE pages p SET access_list_id = s.access_list_id FROM pages s
          WHERE p.title = 'Budget' AND s.title = 'Notes for Gus'",
    ),
    (
        "a page gets a list, and the ones below do not",
        "WITH list AS (
           INSERT INTO access_lists (workspace_id, id, space_id, page_id)
           SELECT workspace_id, uuidv7(), space_id, id FROM pages WHERE title = 'Plan'
           RETURNING id, page_id
         ) UPDATE pages p SET access_list_id = list.id FROM list WHERE p.id = list.page_id",
    ),
    (
        "a page has a list that it does not use",
        "INSERT INTO access_lists (workspace_id, id, space_id, page_id)
         SELECT workspace_id, uuidv7(), space_id, id FROM pages WHERE title = 'Budget'",
    ),
    (
        "a restricted page begins to add to a list that is not the one above",
        "UPDATE access_lists l SET inherits_from = other.access_list_id
           FROM pages p, pages other
          WHERE l.page_id = p.id AND p.title = 'Salaries' AND other.title = 'Notes for Gus'",
    ),
    (
        "a list goes to another page",
        "UPDATE access_lists l SET page_id = other.id FROM pages p, pages other
          WHERE l.page_id = p.id AND p.title = 'Salaries' AND other.title = 'Budget'",
    ),
    (
        "a space gets another default list",
        "WITH old AS (
           UPDATE access_lists l SET page_id = p.id FROM pages p
            WHERE p.title = 'Budget' AND l.space_id = p.space_id AND l.page_id IS NULL
           RETURNING l.workspace_id, l.space_id
         ) INSERT INTO access_lists (workspace_id, id, space_id)
           SELECT workspace_id, uuidv7(), space_id FROM old",
    ),
    (
        "a space loses its default list to a page at its top",
        "UPDATE access_lists l SET page_id = p.id FROM pages p
          WHERE p.title = 'Plan' AND l.space_id = p.space_id AND l.page_id IS NULL",
    ),
    (
        "a page at the top of a space has the list of another page there",
        "UPDATE pages p SET access_list_id = o.access_list_id FROM pages o
          WHERE p.title = 'Plan' AND o.title = 'Left behind'",
    ),
    (
        "an extending list stays behind when the page moves below a restricted one",
        "UPDATE pages SET parent_id = (SELECT id FROM pages WHERE title = 'Salaries')
          WHERE title = 'Notes for Gus'",
    ),
];

#[tokio::test]
async fn a_page_without_the_nearest_list_is_not_stored() -> Result<()> {
    let (test_db, world, _) = world().await?;
    PageWorld::create(&test_db, &world.a).await?;
    for (what, sql) in MISTAKES {
        let mut tx = test_db.pool().begin().await?;
        let done = sqlx::query(sql).execute(&mut *tx).await;
        let done = done.with_context(|| what.to_owned())?;
        assert!(done.rows_affected() > 0, "{what}: it does nothing");
        let committed = tx.commit().await;
        let refused = committed
            .err()
            .with_context(|| format!("{what}: it is stored"))?;
        let refused = refused.into_database_error().context("not from Postgres")?;
        assert_eq!(refused.constraint(), Some("pages_nearest_list"), "{what}");
    }
    test_db.close().await
}

/// What a transaction leaves is what counts, not the steps on the way.
#[tokio::test]
async fn a_mistake_that_is_put_right_before_the_commit_is_none() -> Result<()> {
    let (test_db, world, _) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let mut tx = test_db.pool().begin().await?;
    for list in [pages.restricted_list, pages.team.list] {
        sqlx::query("UPDATE pages SET access_list_id = $2 WHERE id = $1")
            .bind(pages.child.0)
            .bind(list.0)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    test_db.close().await
}
