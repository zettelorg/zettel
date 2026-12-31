use crate::public::{KeptAddress, LinkPlace, LinksOfPage, NewAddress};
use anyhow::{Context as _, Result};
use serde_json::Value;
use zettel_api::{Limit, ParentRef, PublicLinkId, PublicLinkSettings};
use zettel_test_support::fixtures::{PageWorld, Tree};
use zettel_test_support::looked_at;

use super::*;
use crate::write::tests::{scope, world};

fn below(page_id: PageId) -> ParentRef {
    ParentRef::Page { page_id }
}

/// Two pages with the same below them that a visitor sees. Below one of them are many that they do not, and
/// nobody can find that out by the time that the list takes.
#[tokio::test]
async fn hidden_pages_below_a_page_are_not_even_looked_at() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let tree = Tree::new(&test_db, &world.a);
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let mut roots = Vec::new();
    for name in ["Among many", "Alone"] {
        let root = tree.page(pages.team.top(), name).await?;
        for child in ["One", "Two"] {
            tree.page(below(root), child).await?;
        }
        roots.push(root);
    }
    for _ in 0..30 {
        let hidden = tree.page(below(roots[0]), "Hidden").await?;
        tree.restrict(hidden).await?;
        tree.many(hidden, 100).await?;
    }
    sqlx::raw_sql("ANALYZE pages, access_lists, public_links")
        .execute(&db.pool)
        .await?;
    let settings = PublicLinkSettings {
        name: None,
        shows: PublicReach::PageAndBelow,
        ends_at: None,
    };
    let mut work = Vec::new();
    for (number, root) in (1..).zip(roots) {
        let secret = SecretHash::of(&PublicLinkSecret::from_bytes(&[number; 32]));
        let place = LinkPlace {
            workspace: owner.workspace_id(),
            link: PublicLinkId::generate(),
        };
        let address = NewAddress::new(place, secret, KeptAddress::ShownOnce);
        db.create_public_link(&owner, root, &settings, &address)
            .await?;
        let visitor = db.visitor(&secret).await?;
        let list = db.visited_below(&visitor, root, PartOf::default()).await?;
        let titles: Vec<_> = list.items.iter().map(|page| page.title.as_str()).collect();
        assert_eq!(titles, ["One", "Two"]);
        let sql = concat!("EXPLAIN (ANALYZE, FORMAT JSON) ", below!());
        let plan = as_visitor::<(Value,)>(sql, &visitor)
            .bind(root.0)
            .bind(None::<String>)
            .bind(part::limit(Limit::<PublicPageList>::MOST));
        let (plan,) = plan.fetch_one(&db.pool).await?;
        work.push(looked_at(plan.pointer("/0/Plan").context("no plan")?));
        // The next one is not to find another number of links.
        db.revoke_public_links(&owner, root, LinksOfPage::All)
            .await?;
    }
    assert_eq!(work[0], work[1]);
    // The number is a real one, and not one of a plan that this does not understand.
    assert!(work[0] > 20.0, "{work:?}");
    test_db.close().await
}
