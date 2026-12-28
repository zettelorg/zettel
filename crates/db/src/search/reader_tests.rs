use anyhow::{Context as _, Result};
use serde_json::Value;
use zettel_api::{AccessLevel, Grantee, ParentRef};
use zettel_test_support::fixtures::{PageWorld, Tree};

use super::*;
use crate::write::tests::{scope, world};

/// How many rows all steps of a plan have looked at, those that they left out as well.
pub(crate) fn looked_at(plan: &Value) -> f64 {
    let number = |name: &str| plan[name].as_f64().unwrap_or_default();
    let here = number("Actual Rows")
        + number("Rows Removed by Filter")
        + number("Rows Removed by Index Recheck")
        + number("Rows Removed by Join Filter");
    let steps = plan["Plans"].as_array().into_iter().flatten();
    here * number("Actual Loops") + steps.map(looked_at).sum::<f64>()
}

fn below(page_id: PageId) -> ParentRef {
    ParentRef::Page { page_id }
}

/// Two pages with the same below them that somebody can read. Below one of them are thousands that they cannot.
#[tokio::test]
async fn hidden_pages_below_a_page_are_not_even_looked_at() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let tree = Tree::new(&test_db, &world.a);
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let mut roots = Vec::new();
    let mut readable = Vec::new();
    for name in ["Among many", "Alone"] {
        let root = tree.page(pages.team.top(), name).await?;
        let child = tree.page(below(root), "Child").await?;
        let deep = tree.page(below(child), "Deep").await?;
        // Somebody shares one page out of a part that is hidden.
        let hidden = tree.page(below(root), "Hidden").await?;
        tree.restrict(hidden).await?;
        let shared = tree.page(below(hidden), "Shared").await?;
        let list = tree.extend(shared).await?;
        let grantee = Grantee::User {
            user_id: world.a.member.id,
        };
        tree.grant(list, grantee, AccessLevel::View).await?;
        let inside = tree.page(below(shared), "Inside").await?;
        readable.push([child, deep, shared, inside]);
        roots.push((root, hidden));
    }
    let (among_many, hidden) = roots[0];
    tree.many(hidden, 3000).await?;
    for _ in 0..30 {
        let one = tree.page(below(among_many), "One more").await?;
        tree.restrict(one).await?;
    }
    sqlx::raw_sql("ANALYZE pages, access_lists")
        .execute(&db.pool)
        .await?;

    let mut work = Vec::new();
    for ((root, _), mut readable) in roots.into_iter().zip(readable) {
        let mut below = db.pages_below(&member, &[root]).await?;
        below.sort_unstable();
        readable.sort_unstable();
        assert_eq!(below, readable);
        let sql = concat!("EXPLAIN (ANALYZE, FORMAT JSON) ", below!());
        let plan = as_reader::<(Value,)>(sql, &member).bind(uuids(&[root]));
        let (plan,) = plan.fetch_one(&db.pool).await?;
        work.push(looked_at(plan.pointer("/0/Plan").context("no plan")?));
    }
    assert_eq!(work[0], work[1]);
    // The number is a real one, and not one of a plan that this does not understand.
    assert!(work[0] > 20.0, "{work:?}");
    test_db.close().await
}
