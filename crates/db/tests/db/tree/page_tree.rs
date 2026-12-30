//! Some levels of the tree at once. That they are the ones of the list of all pages, for everybody and from everywhere,
//! is compared in `worlds.rs`.

use anyhow::{Context as _, Result};
use zettel_api::{
    AccessLevel, ApiErrorCode, Grantee, PageId, PageTree, ParentRef, SubpageCount, TreeDepth,
    TreeItem, TreeItemId, TreeLimit,
};
use zettel_db::{Db, Scope, TreeStart, WantedTree};
use zettel_test_support::fixtures::{DatabaseWorld, PageWorld, Tree};

use super::outline::Outline;
use crate::support::{refusal, scope, world};

fn wanted(start: TreeStart) -> WantedTree {
    WantedTree {
        start,
        depth: TreeDepth::default(),
        limit: TreeLimit::default(),
        after: None,
    }
}

async fn tree(db: &Db, reader: &Scope, start: TreeStart) -> Result<PageTree> {
    Ok(db.page_tree(reader, wanted(start)).await?)
}

/// Each line as its depth, its title and how much is below it.
fn lines(tree: &PageTree) -> Vec<String> {
    let line = |item: &TreeItem| {
        let detached = if item.is_detached() { " detached" } else { "" };
        let (indent, title) = ("  ".repeat(item.depth().into()), item.title());
        format!("{indent}{title} {}{detached}", item.subpages().get())
    };
    tree.items.iter().map(line).collect()
}

#[tokio::test]
async fn everybody_sees_the_spaces_and_pages_that_they_can_open() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let all = tree(&db, &member, TreeStart::Everything).await?;
    // `Salaries` is one level too deep, and `Budget` says that it is there. `Minutes` is in a space that the
    // member cannot open.
    let expected = [
        "General 1",
        "  Plan 2",
        "    Budget 1",
        "    Notes for Gus 0",
        "Private 1",
        "  Diary 0",
        "Minutes 0 detached",
    ];
    assert_eq!(lines(&all), expected);
    assert_eq!(all.next, None);

    // The owner cannot open `Salaries`, and nothing says that there is something below `Budget`.
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let plan = tree(&db, &owner, TreeStart::Page(pages.root)).await?;
    assert_eq!(lines(&plan), ["Plan 2", "  Budget 0", "  Notes for Gus 0"]);

    // The guest was given one page.
    let guest = scope(&db, &world.a.guest, world.a.id).await?;
    let own = tree(&db, &guest, TreeStart::Everything).await?;
    assert_eq!(lines(&own), ["Notes for Gus 0 detached"]);
    let own = tree(&db, &guest, TreeStart::Page(pages.extended)).await?;
    assert_eq!(lines(&own), ["Notes for Gus 0 detached"]);
    for start in [
        TreeStart::Page(pages.root),
        TreeStart::Page(PageId::generate()),
        TreeStart::Space(pages.team.id),
    ] {
        let refused = refusal(db.page_tree(&guest, wanted(start)).await)?;
        assert_eq!(refused.code, ApiErrorCode::NotFound, "{start:?}");
    }
    let refused = db.page_tree(&member, wanted(TreeStart::Page(pages.trashed)));
    assert_eq!(refusal(refused.await)?.code, ApiErrorCode::PageTrashed);
    test_db.close().await
}

/// They can be many, and the database lists them itself. Whoever cannot open the database has nothing else that lists
/// the one row that is shared with them.
#[tokio::test]
async fn a_row_is_there_only_for_whoever_cannot_open_its_database() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let pages = PageWorld::create(&test_db, a).await?;
    let made = DatabaseWorld::create(&test_db, a, &pages).await?;
    let guest = Grantee::User {
        user_id: a.guest.id,
    };
    let fixtures = Tree::new(&test_db, a);
    fixtures
        .grant(made.payroll_list, guest, AccessLevel::View)
        .await?;
    let below_a_row = ParentRef::Page {
        page_id: made.seeds,
    };
    fixtures.page(below_a_row, "Below a row").await?;

    let member = scope(&db, &a.member, a.id).await?;
    let whole = tree(&db, &member, TreeStart::Page(made.tasks)).await?;
    let [TreeItem::Database { id, subpages, .. }] = whole.items.as_slice() else {
        panic!("a database is one line: {whole:?}");
    };
    assert_eq!((*id, *subpages), (made.tasks, SubpageCount::MIN));
    // Whoever has found a row can look below it.
    let row = tree(&db, &member, TreeStart::Page(made.seeds)).await?;
    assert_eq!(row.items.len(), 2, "{row:?}");

    for person in [&a.member, &a.admin, &a.guest] {
        let reader = scope(&db, person, a.id).await?;
        let outline = Outline::read(&db, &reader).await?;
        for start in [
            TreeStart::Everything,
            TreeStart::Space(pages.team.id),
            TreeStart::Page(made.reading),
        ] {
            let compared = outline.compare((&db, &reader), start, (5, 2));
            compared.await.with_context(|| format!("{start:?}"))?;
        }
    }
    let guest = scope(&db, &a.guest, a.id).await?;
    let own = tree(&db, &guest, TreeStart::Everything).await?;
    let ids: Vec<_> = own.items.iter().map(TreeItem::id).collect();
    assert!(ids.contains(&made.payroll.into()), "{own:?}");
    assert!(!ids.contains(&made.novel.into()), "{own:?}");
    test_db.close().await
}

#[tokio::test]
async fn a_long_list_comes_in_parts_and_its_length_is_counted_to_a_thousand() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let made = sqlx::query(
        "INSERT INTO pages (workspace_id, id, space_id, parent_id, position, access_list_id, title)
         SELECT $1, uuidv7(), $2, $3, 'd' || lpad(i::text, 6, '0'), $4, 'Page ' || i FROM generate_series(1, 1001) i",
    )
    .bind(world.a.id.0)
    .bind(pages.team.id.0)
    .bind(pages.child.0)
    .bind(pages.team.list.0)
    .execute(test_db.pool())
    .await?;
    assert_eq!(made.rows_affected(), 1001);
    // The owner cannot open the one page that was there before.
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let mut ask = WantedTree {
        limit: TreeLimit::MAX,
        ..wanted(TreeStart::Page(pages.child))
    };
    let (mut titles, mut sizes) = (Vec::new(), Vec::new());
    loop {
        let part = db.page_tree(&owner, ask).await?;
        sizes.push(part.items.len());
        if ask.after.is_none() {
            assert_eq!(part.items[0].subpages(), SubpageCount::MAX);
        }
        let below = part.items.iter().filter(|item| item.depth() == 1);
        titles.extend(below.map(|item| item.title().to_owned()));
        let Some(next) = part.next else { break };
        assert_eq!(part.items.last().map(TreeItem::id), Some(next));
        ask.after = Some(next);
    }
    assert_eq!(sizes, [500, 500, 2]);
    let expected: Vec<_> = (1..=1001).map(|number| format!("Page {number}")).collect();
    assert_eq!(titles, expected);
    test_db.close().await
}

/// A part goes on behind something that is in the list still. Anything else is refused, and never taken for the
/// beginning or the end.
#[tokio::test]
async fn a_place_that_is_not_in_the_list_is_refused() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let ask = async |start, after: TreeItemId| {
        let wanted = WantedTree {
            after: Some(after),
            ..wanted(start)
        };
        db.page_tree(&owner, wanted).await
    };
    let (root, team) = (TreeStart::Page(pages.root), TreeStart::Space(pages.team.id));
    let nowhere = PageId::generate();
    let mut refusals = Vec::new();
    for (start, after) in [
        // There is none, and one that the owner cannot open: they are told the same.
        (root, nowhere.into()),
        (root, pages.restricted.into()),
        (TreeStart::Everything, pages.closed.id.into()),
        (team, pages.shared.into()),
        // In another list.
        (root, pages.root.into()),
        (team, pages.child.into()),
        (team, pages.empty.id.into()),
        (TreeStart::Everything, pages.root.into()),
    ] {
        // What the list is about is a good place: a part of one item ends there.
        if start == root && after == TreeItemId::from(pages.root) {
            assert_eq!(lines(&ask(start, after).await?).len(), 2);
            continue;
        }
        refusals.push(refusal(ask(start, after).await)?);
    }
    refusals.dedup();
    assert_eq!(refusals.len(), 1, "{refusals:?}");
    assert_eq!(refusals[0].code, ApiErrorCode::BadRequest);

    // One that goes into the trash keeps its place.
    let behind = ask(root, pages.child.into()).await?;
    assert_eq!(lines(&behind), ["  Notes for Gus 0"]);
    Tree::new(&test_db, &world.a).trash(pages.child).await?;
    assert_eq!(ask(root, pages.child.into()).await?, behind);
    test_db.close().await
}
