use anyhow::{Context as _, Result};
use serde_json::Value;
use zettel_test_support::fixtures::{PageWorld, Tree};
use zettel_test_support::looked_at;

use super::*;
use crate::write::tests::{scope, world};
use zettel_api::Limit;

/// How many rows Postgres looks at for the first part of the tree.
async fn work(db: &Db, who: &Scope) -> Result<f64> {
    sqlx::raw_sql("ANALYZE pages, access_lists, public_links")
        .execute(&db.pool)
        .await?;
    let sql = concat!("EXPLAIN (ANALYZE, FORMAT JSON) ", tree_part!());
    let plan = as_reader::<(Value,)>(sql, who)
        .bind(Uuid::nil())
        .bind(part::limit(Limit::<TreePage>::MOST));
    let (plan,) = plan.fetch_one(&db.pool).await?;
    Ok(looked_at(plan.pointer("/0/Plan").context("no plan")?))
}

/// How many pages in a part of the tree a link shows.
async fn public(db: &Db, who: &Scope) -> Result<usize> {
    let part = db.tree_page(who, PartOf::default()).await?;
    Ok(part.items.iter().filter(|page| page.is_public).count())
}

/// Links show thousands of pages. Whoever reads all of them looks each up in a table, and does not go through the
/// others for it. And for whoever reads a few it makes no difference how many the links show.
#[tokio::test]
async fn what_the_marks_cost_is_that_of_the_pages_that_are_read() -> Result<()> {
    const MANY: i32 = 3000;
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let tree = Tree::new(&test_db, &world.a);
    tree.many(pages.root, MANY).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let guest = scope(&db, &world.a.guest, world.a.id).await?;
    let of_all = work(&db, &member).await?;
    let of_few = work(&db, &guest).await?;
    // The number is a real one, and not one of a plan that this does not understand.
    assert!(of_all > f64::from(MANY), "{of_all}");

    // First one link that shows all of them, and then one on every third page as well.
    for is_first in [true, false] {
        let made = sqlx::query(
            "INSERT INTO public_links (workspace_id, id, page_id, secret_sha256, shows, kept_by)
             SELECT workspace_id, uuidv7(), id, sha256(id::text::bytea), 'page_and_below', $3
               FROM pages
              WHERE workspace_id = $1 AND CASE WHEN $4 THEN id = $2 ELSE title ~ '^Page .*[147]$' END",
        )
        .bind(world.a.id.0)
        .bind(pages.root.0)
        .bind(world.a.owner.id.0)
        .bind(is_first);
        made.execute(&db.pool).await?;
        assert!(public(&db, &member).await? > 3000);
        assert_eq!(public(&db, &guest).await?, 1);

        let more = work(&db, &member).await? - of_all;
        assert!(more < 100.0 * f64::from(MANY), "{more} for all, {is_first}");
        let more = work(&db, &guest).await? - of_few;
        assert!(more < f64::from(MANY), "{more} for a few, {is_first}");
    }
    test_db.close().await
}
