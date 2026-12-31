//! What a reader gets of the tree, and what it never tells them.

use anyhow::{Context as _, Result};
use zettel_api::{
    AccessLevel, Grantee, OtherName, Page, PageId, PageNode, PageState, ParentRef, PartOf,
    Placement, Position, SubpageCopy,
};
use zettel_db::PageIds;
use zettel_test_support::fixtures::{PageWorld, Tree};

use crate::support::{copy_pages, refused_as, scope, world};

fn ids(ids: &[PageId]) -> Result<PageIds> {
    Ok(PageIds::try_from(ids.to_vec())?)
}

#[tokio::test]
async fn a_long_tree_comes_in_parts_without_gaps() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let space = Tree::new(&test_db, &world.a).team_space("Big").await?;
    let tree = Tree::new(&test_db, &world.a);
    let everyone = Grantee::Everyone;
    tree.grant(space.list, everyone, AccessLevel::View).await?;
    // A page that is not listed must not make the part it would be in shorter.
    let trashed = tree.page(space.top(), "Old").await?;
    tree.trash(trashed).await?;
    let made = sqlx::query(
        "INSERT INTO pages (workspace_id, id, space_id, position, access_list_id)
         SELECT $1, uuidv7(), $2, 'd' || lpad(i::text, 6, '0'), $3 FROM generate_series(1, 5001) i",
    )
    .bind(world.a.id.0)
    .bind(space.id.0)
    .bind(space.list.0)
    .execute(test_db.pool())
    .await?;
    assert_eq!(made.rows_affected(), 5001);

    let member = scope(&db, &world.a.member, world.a.id).await?;
    let first = db.tree_page(&member, PartOf::default()).await?;
    assert_eq!(first.items.len(), 5000);
    let next = first.next.context("there is one more")?;
    assert_eq!(first.items.last().map(|page| page.id), Some(next));
    let second = db.tree_page(&member, PartOf::behind(Some(next))).await?;
    assert_eq!((second.items.len(), second.next), (1, None));
    let mut all: Vec<PageId> = [first.items, second.items]
        .concat()
        .iter()
        .map(|page| page.id)
        .collect();
    assert!(all.is_sorted());
    all.dedup();
    assert_eq!(all.len(), 5001);

    // Exactly one part.
    test_db
        .run(
            "DELETE FROM pages WHERE id = $1::uuid",
            &[&all[0].0.to_string()],
        )
        .await?;
    let only = db.tree_page(&member, PartOf::default()).await?;
    assert_eq!((only.items.len(), only.next), (5000, None));
    test_db.close().await
}

/// `Salaries` is below `Budget` and restricted to the member, and `Minutes` is at the top of a space
/// that the member cannot open.
#[tokio::test]
async fn a_page_does_not_name_what_its_reader_cannot_see() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let guest = scope(&db, &world.a.guest, world.a.id).await?;
    let tree = db.tree_page(&guest, PartOf::default()).await?;
    let [node] = tree.items.as_slice() else {
        panic!("the guest sees one page: {tree:?}");
    };
    assert_eq!(
        (node.id, node.in_space_id, node.placement(), &node.sort_key),
        (pages.extended, None, Placement::Detached, &None)
    );
    assert_eq!(node.level, AccessLevel::Comment);
    // In no field at all, whatever is added to the type.
    let access = db.page_access(&guest, pages.extended, AccessLevel::View);
    let page = format!("{:?}", db.page(&access.await?).await?);
    let list = format!(
        "{tree:?}{:?}",
        db.pages_by_id(&guest, &ids(&[pages.extended])?).await?
    );
    for hidden in [pages.root.0, pages.team.id.0, pages.team.list.0] {
        for answer in [&page, &list] {
            assert!(!answer.contains(&hidden.to_string()), "{hidden}: {answer}");
        }
    }

    let member = scope(&db, &world.a.member, world.a.id).await?;
    let tree = db.tree_page(&member, PartOf::default()).await?;
    let at = |page| tree.items.iter().find(|node| node.id == page);
    let shared = at(pages.shared).context("the member may edit it")?;
    assert_eq!(
        (shared.in_space_id, shared.placement(), &shared.sort_key),
        (None, Placement::Root, &None)
    );
    let restricted = at(pages.restricted).context("it is theirs")?;
    let below_child = Placement::Child {
        parent_id: pages.child,
    };
    assert_eq!(
        (restricted.in_space_id, restricted.placement()),
        (Some(pages.team.id), below_child)
    );
    let first = Position::try_from("a0".to_owned())?;
    assert_eq!(restricted.sort_key, Some(first));
    test_db.close().await
}

#[tokio::test]
async fn trashed_pages_are_in_no_list_but_can_be_opened() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let trashed = [pages.trashed, pages.trashed_child];
    let tree = db.tree_page(&member, PartOf::default()).await?;
    assert!(tree.items.iter().all(|page| !trashed.contains(&page.id)));
    assert_eq!(db.pages_by_id(&member, &ids(&trashed)?).await?, []);
    for page in trashed {
        let access = db.page_access(&member, page, AccessLevel::View).await?;
        let Page {
            state, created_by, ..
        } = db.page(&access).await?;
        let PageState::Trashed { by, .. } = state else {
            panic!("it is live");
        };
        assert_eq!(by.map(|person| person.user_id), Some(world.a.member.id));
        let owner = Some(world.a.owner.id);
        assert_eq!(created_by.map(|person| person.user_id), owner);
    }
    test_db.close().await
}

#[tokio::test]
async fn the_other_names_of_a_page_come_wherever_its_title_does() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let sql = "UPDATE pages SET other_names = ARRAY['Vacation', 'PTO'] WHERE id = $1::uuid";
    let page = pages.extended;
    test_db.run(sql, &[&page.0.to_string()]).await?;
    let names = |node: &PageNode| -> Vec<String> {
        let names = node.other_names.iter().map(OtherName::as_str);
        names.map(str::to_owned).collect()
    };
    let guest = scope(&db, &world.a.guest, world.a.id).await?;
    let access = db.page_access(&guest, page, AccessLevel::View).await?;
    let opened = db.page(&access).await?.into();
    let tree = db.tree_page(&guest, PartOf::default()).await?.items;
    let asked = db.pages_by_id(&guest, &ids(&[page])?).await?;
    for node in [&opened, &tree[0], &asked[0]] {
        assert_eq!(
            (node.id, names(node)),
            (page, vec!["Vacation".into(), "PTO".into()])
        );
    }
    // They lead to one page, so a copy does not have them.
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let copy = copy_pages(&db, &member, page, SubpageCopy::None).await?;
    assert_eq!(copy.other_names, []);
    test_db.close().await
}

/// Neither are they counted, nor does anything say that they were left out.
#[tokio::test]
async fn pages_that_cannot_be_seen_are_absent_when_asked_for() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let elsewhere = PageWorld::create(&test_db, &world.b).await?;
    let both = scope(&db, &world.both, world.a.id).await?;
    let asked = ids(&[
        pages.child,
        pages.restricted,
        pages.trashed,
        elsewhere.root,
        PageId::generate(),
        pages.root,
        pages.root,
    ])?;
    let found = db.pages_by_id(&both, &asked).await?;
    let found: Vec<PageId> = found.iter().map(|page| page.id).collect();
    assert_eq!(found, [pages.root, pages.child]);
    test_db.close().await
}

/// The proof that somebody could read a page is older than the answer.
#[tokio::test]
async fn a_page_is_not_shown_after_its_reader_lost_it() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let guest = scope(&db, &world.a.guest, world.a.id).await?;
    let access = db.page_access(&guest, pages.extended, AccessLevel::View);
    let access = access.await?;
    let list = pages.extended_list.0.to_string();
    let revoke = "DELETE FROM access_grants WHERE access_list_id = $1::uuid";
    test_db.run(revoke, &[&list]).await?;
    let refused = refused_as(db.page(&access).await);
    assert_eq!(refused, Some(zettel_api::ApiErrorCode::NotFound));
    test_db.close().await
}

/// Somebody new in a workspace, and somebody whose space is empty.
#[tokio::test]
async fn whoever_sees_nothing_gets_an_empty_tree_and_an_empty_trash() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let tree = Tree::new(&test_db, &world.a);
    let space = tree.team_space("Closed").await?;
    let page_id = tree.page(space.top(), "Hidden").await?;
    tree.page(ParentRef::Page { page_id }, "Below").await?;
    let old = tree.page(space.top(), "Old").await?;
    tree.trash(old).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let part = db.tree_page(&owner, PartOf::default()).await?;
    assert_eq!((part.items, part.next), (Vec::new(), None));
    assert_eq!(db.trash(&owner, PartOf::default()).await?.items, []);
    test_db.close().await
}
