//! Several pages that go to another space, with pages below them that have lists of their own.

use std::collections::BTreeMap;

use anyhow::Result;
use uuid::Uuid;
use zettel_api::{AccessChangeConsent, AccessListId, MovePages, PageId, PagesMove, SpaceId};
use zettel_test_support::fixtures::Tree;

use super::support::{Stage, below};

/// Where a page is, and the list that decides about it.
#[derive(Debug, PartialEq, Eq)]
struct Kept {
    space: SpaceId,
    parent: Option<PageId>,
    list: AccessListId,
    own: Own,
}

/// The list of its own that a page has.
#[derive(Debug, PartialEq, Eq)]
enum Own {
    None,
    Alone,
    AddsTo(AccessListId),
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    space_id: Uuid,
    parent_id: Option<Uuid>,
    access_list_id: Uuid,
    own_list: Option<Uuid>,
    own_space: Option<Uuid>,
    inherits_from: Option<Uuid>,
}

/// What is stored about every page of the workspace.
async fn kept(stage: &Stage) -> Result<BTreeMap<PageId, Kept>> {
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT p.id, p.space_id, p.parent_id, p.access_list_id, l.id AS own_list, l.space_id AS own_space,
                l.inherits_from
           FROM pages p LEFT JOIN access_lists l ON l.page_id = p.id WHERE p.workspace_id = $1",
    )
    .bind(stage.world.a.id.0)
    .fetch_all(stage.test_db.pool())
    .await?;
    let mut pages = BTreeMap::new();
    for row in rows {
        let own = match (row.own_list, row.inherits_from) {
            (None, _) => Own::None,
            (Some(_), None) => Own::Alone,
            (Some(_), Some(above)) => Own::AddsTo(AccessListId(above)),
        };
        if let Some(list) = row.own_list {
            assert_eq!(list, row.access_list_id, "a page uses its own list");
            assert_eq!(
                row.own_space,
                Some(row.space_id),
                "a list goes with its page"
            );
        }
        let kept = Kept {
            space: SpaceId(row.space_id),
            parent: row.parent_id.map(PageId),
            list: AccessListId(row.access_list_id),
            own,
        };
        pages.insert(PageId(row.id), kept);
    }
    Ok(pages)
}

/// One of the pages has a list of its own, and one is in that space already. Whatever took its access from the old place
/// takes it from the new one, and nothing else does. All other pages stay as they are.
#[tokio::test]
async fn whatever_is_below_them_keeps_its_own_list_and_takes_the_rest_from_the_new_place()
-> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages, owner) = (&stage.db, &stage.pages, &stage.owner);
    let tree = Tree::new(&stage.test_db, &stage.world.a);
    let extended = tree.page(pages.team.top(), "Extended").await?;
    let extended_list = tree.extend(extended).await?;
    let plain = tree.page(below(extended), "Plain").await?;
    let adding = tree.page(below(plain), "Adding").await?;
    let adding_list = tree.extend(adding).await?;
    let closed = tree.page(below(extended), "Closed").await?;
    let closed_list = tree.restrict(closed).await?;
    // Those are in the space already, below a page that stays.
    let holder = tree.page(pages.empty.top(), "Holder").await?;
    tree.extend(holder).await?;
    let near = tree.page(below(holder), "Near").await?;
    let near_below = tree.page(below(near), "Below").await?;
    let near_adding = tree.page(below(near), "Near and adding").await?;
    let near_list = tree.extend(near_adding).await?;

    let mut expected = kept(&stage).await?;
    let to = MovePages {
        page_ids: vec![pages.root, near, extended],
        parent_page_id: None,
        space_id: Some(pages.empty.id),
        before_page_id: None,
        after_page_id: None,
        position: None,
        access_change: AccessChangeConsent::Accept,
    };
    db.move_pages(owner, &PagesMove::try_from(to)?).await?;

    let above = pages.empty.list;
    for (page, parent, list, own) in [
        (pages.root, None, above, Own::None),
        (pages.child, Some(pages.root), above, Own::None),
        (
            pages.restricted,
            Some(pages.child),
            pages.restricted_list,
            Own::Alone,
        ),
        (
            pages.extended,
            Some(pages.root),
            pages.extended_list,
            Own::AddsTo(above),
        ),
        (extended, None, extended_list, Own::AddsTo(above)),
        (plain, Some(extended), extended_list, Own::None),
        (adding, Some(plain), adding_list, Own::AddsTo(extended_list)),
        (closed, Some(extended), closed_list, Own::Alone),
        (near, None, above, Own::None),
        (near_below, Some(near), above, Own::None),
        (near_adding, Some(near), near_list, Own::AddsTo(above)),
    ] {
        let space = pages.empty.id;
        let now = Kept {
            space,
            parent,
            list,
            own,
        };
        expected.insert(page, now);
    }
    assert_eq!(kept(&stage).await?, expected);
    let order = stage.titles(pages.empty.top()).await?;
    assert_eq!(order, ["Holder", "Plan", "Near", "Extended"]);
    stage.close().await
}
