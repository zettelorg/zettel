//! Some levels of the tree at once. That they are the ones of the list of all pages, for everybody and from everywhere,
//! is compared in `worlds.rs`, and how many calls it takes to read everything is counted in `crawl.rs`.

use anyhow::{Context as _, Result};
use zettel_api::{
    AccessChangeConsent, AccessLevel, ApiErrorCode, Grantee, Limit, ListLimit, NewPlace, PageId,
    PageMove, PageTree, ParentRef, Position, SpaceGroup, SpacePlace, SubpageCount, TreeCursor,
    TreeDepth, TreeItem, TreeItemKind, TreePlace,
};
use zettel_db::{Db, PageIds, Scope, TreeFrom, WantedTree};
use zettel_test_support::fixtures::{DatabaseWorld, PageWorld, Tree};

use super::outline::{Outline, usual};
use crate::support::{refusal, scope, world};

pub(super) fn pages<const N: usize>(ids: [PageId; N]) -> Result<TreeFrom> {
    Ok(TreeFrom::Pages(PageIds::try_from(ids.to_vec())?))
}

async fn tree(db: &Db, reader: &Scope, from: TreeFrom) -> Result<PageTree> {
    Ok(db.page_tree(reader, &usual(from)).await?)
}

/// Everything, as deep as somebody can ask for it.
async fn deep(db: &Db, reader: &Scope) -> Result<PageTree> {
    let wanted = WantedTree {
        depth: TreeDepth::MAX,
        ..usual(TreeFrom::Everything)
    };
    Ok(db.page_tree(reader, &wanted).await?)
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
    let made = PageWorld::create(&test_db, &world.a).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    // Whoever says nothing gets the first look at it: each space, and what is at its top.
    let first = tree(&db, &member, TreeFrom::Everything).await?;
    let expected = [
        "General 1",
        "  Plan 2",
        "Private 1",
        "  Diary 0",
        "Minutes 0 detached",
    ];
    assert_eq!(lines(&first), expected);
    let all = deep(&db, &member).await?;
    // `Minutes` is in a space that the member cannot open.
    let expected = [
        "General 1",
        "  Plan 2",
        "    Budget 1",
        "      Salaries 0",
        "    Notes for Gus 0",
        "Private 1",
        "  Diary 0",
        "Minutes 0 detached",
    ];
    assert_eq!(lines(&all), expected);
    assert_eq!(all.next, None);
    // Each says where it is, as far as the member may know.
    let places = all
        .items
        .iter()
        .map(|item| (item.parent_page_id(), item.in_space_id()));
    let places: Vec<_> = places.collect();
    // A space is in none, and is the one that its id says.
    assert_eq!(places[0], (None, None));
    assert_eq!(places[1], (None, Some(made.team.id)));
    assert_eq!(places[3], (Some(made.child), Some(made.team.id)));
    assert_eq!(places[7], (None, None));

    // The owner cannot open `Salaries`, and nothing says that there is something below `Budget`.
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let plan = tree(&db, &owner, pages([made.root])?).await?;
    assert_eq!(lines(&plan), ["Plan 2", "  Budget 0", "  Notes for Gus 0"]);

    // The guest was given one page.
    let guest = scope(&db, &world.a.guest, world.a.id).await?;
    let own = tree(&db, &guest, TreeFrom::Everything).await?;
    assert_eq!(lines(&own), ["Notes for Gus 0 detached"]);
    let team = usual(TreeFrom::Space(made.team.id));
    let refused = refusal(db.page_tree(&guest, &team).await)?;
    assert_eq!(refused.code, ApiErrorCode::NotFound);
    test_db.close().await
}

/// They come in the order that was asked for, and one that is not there is told in no other way than one that is hidden.
#[tokio::test]
async fn several_pages_are_shown_at_once_and_those_that_are_not_there_are_left_out() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let made = PageWorld::create(&test_db, &world.a).await?;
    let guest = scope(&db, &world.a.guest, world.a.id).await?;
    let nowhere = PageId::generate();
    let some = [made.root, nowhere, made.extended, made.trashed];
    let own = tree(&db, &guest, pages(some)?).await?;
    assert_eq!(lines(&own), ["Notes for Gus 0 detached"]);
    for hidden in [made.root, nowhere] {
        let own = tree(&db, &guest, pages([hidden])?).await?;
        assert_eq!((own.items.len(), own.next), (0, None));
    }

    let member = scope(&db, &world.a.member, world.a.id).await?;
    let some = [made.child, made.trashed, made.root, made.child];
    let both = tree(&db, &member, pages(some)?).await?;
    let expected = [
        "Budget 1",
        "  Salaries 0",
        "Plan 2",
        "  Budget 1",
        "    Salaries 0",
        "  Notes for Gus 0",
    ];
    assert_eq!(lines(&both), expected);
    // With room for one, only the shorter list is there. Asked for alone, the other one is cut.
    let one = |from| WantedTree {
        limit: Limit::ONE,
        ..usual(from)
    };
    let both = one(pages([made.root, made.child])?);
    let short = db.page_tree(&member, &both).await?;
    assert_eq!(lines(&short), ["Plan 2", "Budget 1", "  Salaries 0"]);
    assert_eq!(short.next, None);
    let cut = db.page_tree(&member, &one(pages([made.root])?)).await?;
    assert_eq!(lines(&cut), ["Plan 2", "  Budget 1"]);
    let next = cut.next.context("it is cut")?;
    let rest = db.page_tree(&member, &one(TreeFrom::After(next))).await?;
    assert_eq!(lines(&rest), ["  Notes for Gus 0"]);
    assert_eq!(rest.next, None);
    test_db.close().await
}

/// They can be many, so they are counted, and shown to whoever asks for the database. Whoever cannot open it sees the one row
/// that is shared with them.
#[tokio::test]
async fn the_rows_of_a_database_are_shown_only_if_it_is_asked_for() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let there = PageWorld::create(&test_db, a).await?;
    let made = DatabaseWorld::create(&test_db, a, &there).await?;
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
    let below_a_row = fixtures.page(below_a_row, "Below a row").await?;

    let member = scope(&db, &a.member, a.id).await?;
    let above = tree(&db, &member, pages([there.child])?).await?;
    let tasks = above
        .items
        .iter()
        .find(|item| item.id() == made.tasks.into());
    let tasks = tasks.context("the database is in the tree")?;
    assert_eq!(tasks.kind(), TreeItemKind::Database);
    assert_eq!(tasks.subpages(), SubpageCount::try_from(3)?);
    let has_rows = |tree: &PageTree| {
        let ids: Vec<_> = tree.items.iter().map(TreeItem::id).collect();
        [made.seeds, below_a_row, made.payroll].map(|row| ids.contains(&row.into()))
    };
    assert_eq!(has_rows(&above), [false; 3]);
    let rows = tree(&db, &member, pages([made.tasks])?).await?;
    assert_eq!(has_rows(&rows), [true; 3]);

    for person in [&a.member, &a.admin, &a.guest] {
        let reader = scope(&db, person, a.id).await?;
        let outline = Outline::read(&db, &reader).await?;
        for from in [
            TreeFrom::Everything,
            TreeFrom::Space(there.team.id),
            pages([made.reading])?,
            pages([made.tasks, made.seeds, there.root])?,
        ] {
            let compared = outline.compare((&db, &reader), &from, (5, 2));
            compared.await.with_context(|| format!("{from:?}"))?;
        }
    }
    let guest = scope(&db, &a.guest, a.id).await?;
    let own = tree(&db, &guest, TreeFrom::Everything).await?;
    assert_eq!(has_rows(&own), [false, false, true]);
    test_db.close().await
}

#[tokio::test]
async fn a_long_list_comes_in_parts_and_its_length_is_counted_to_a_thousand() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let there = PageWorld::create(&test_db, &world.a).await?;
    let made = sqlx::query(
        "INSERT INTO pages (workspace_id, id, space_id, parent_id, position, access_list_id, title)
         SELECT $1, uuidv7(), $2, $3, 'd' || lpad(i::text, 6, '0'), $4, 'Page ' || i FROM generate_series(1, 1001) i",
    )
    .bind(world.a.id.0)
    .bind(there.team.id.0)
    .bind(there.child.0)
    .bind(there.team.list.0)
    .execute(test_db.pool())
    .await?;
    assert_eq!(made.rows_affected(), 1001);
    // The owner cannot open the one page that was there before.
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let mut ask = WantedTree {
        limit: Limit::MOST,
        ..usual(pages([there.child])?)
    };
    let (mut titles, mut sizes) = (Vec::new(), Vec::new());
    loop {
        let part = db.page_tree(&owner, &ask).await?;
        if sizes.is_empty() {
            assert_eq!(part.items[0].subpages(), SubpageCount::MAX);
        }
        sizes.push(part.items.len());
        let below = part.items.iter().filter(|item| item.depth() == 1);
        titles.extend(below.map(|item| item.title().to_owned()));
        let Some(next) = part.next else { break };
        ask.from = TreeFrom::After(next);
    }
    // The page that was asked for is there beside what has room.
    assert_eq!(sizes, [501, 500, 1]);
    let expected: Vec<_> = (1..=1001).map(|number| format!("Page {number}")).collect();
    assert_eq!(titles, expected);
    test_db.close().await
}

/// A list goes on behind the place where the last page was, and not behind where that page is now.
#[tokio::test]
async fn nothing_is_missing_after_the_last_page_of_a_part_was_moved() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let there = PageWorld::create(&test_db, &world.a).await?;
    let fixtures = Tree::new(&test_db, &world.a);
    let above = fixtures.page(there.team.top(), "Above").await?;
    let parent = ParentRef::Page { page_id: above };
    let mut made = Vec::new();
    for title in ["A", "B", "C", "D"] {
        made.push(fixtures.page(parent, title).await?);
    }
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let first = WantedTree {
        limit: Limit::read(Some(ListLimit::try_from(2)?))?,
        ..usual(pages([above])?)
    };
    let first = db.page_tree(&member, &first).await?;
    assert_eq!(lines(&first), ["Above 4", "  A 0", "  B 0"]);
    let next = first.next.context("it is cut")?;
    let rest = async || tree(&db, &member, TreeFrom::After(next.clone())).await;
    assert_eq!(lines(&rest().await?), ["  C 0", "  D 0"]);
    for (place, expected) in [
        // It is behind the place now, so it comes once more, and C and D are there.
        (NewPlace::last_in(parent), vec!["  C 0", "  D 0", "  B 0"]),
        (NewPlace::first_in(parent), vec!["  C 0", "  D 0"]),
    ] {
        let to = PageMove {
            place,
            access_change: AccessChangeConsent::Ask,
        };
        db.move_page(&member, made[1], &to).await?;
        assert_eq!(lines(&rest().await?), expected);
    }
    fixtures.trash(made[1]).await?;
    assert_eq!(lines(&rest().await?), ["  C 0", "  D 0"]);
    test_db.close().await
}

/// A cursor is only text that somebody sends. It opens nothing, and a list that is hidden is told in no other way than one
/// that is not there.
#[tokio::test]
async fn a_list_that_is_not_there_is_refused() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let there = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let position = Position::try_from("00".to_owned())?;
    let below = |page_id| TreePlace::Below {
        page_id,
        position: position.clone(),
    };
    let top = |space_id| TreePlace::Top {
        space_id,
        position: position.clone(),
    };
    let detached = |space_id| TreePlace::Detached {
        space_id: Some(space_id),
        id: PageId::generate(),
    };
    let nowhere = zettel_api::SpaceId::generate();
    let after = |place: TreePlace| TreeFrom::After(TreeCursor::from(place));
    let mut refusals = Vec::new();
    for place in [
        below(PageId::generate()),
        below(there.restricted),
        below(there.trashed),
        top(nowhere),
        top(there.closed.id),
        detached(nowhere),
        detached(there.closed.id),
    ] {
        let refused = db.page_tree(&owner, &usual(after(place))).await;
        refusals.push(refusal(refused)?);
    }
    refusals.dedup();
    assert_eq!(refusals.len(), 1, "{refusals:?}");
    assert_eq!(refusals[0].code, ApiErrorCode::BadRequest);

    let rest = tree(&db, &owner, after(below(there.root))).await?;
    assert_eq!(lines(&rest), ["  Budget 0", "  Notes for Gus 0"]);
    // Behind all spaces of the team are the private ones, and the owner can open none.
    let place = TreePlace::Space(SpacePlace {
        group: SpaceGroup::Private,
        position,
        id: nowhere,
    });
    let rest = tree(&db, &owner, after(place)).await?;
    assert_eq!(rest.items.len(), 0);
    test_db.close().await
}

/// The spaces are read before the pages in them. Somebody changes a page in between, and the answer is still of one moment.
#[tokio::test]
async fn all_levels_are_of_one_moment() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let there = PageWorld::create(&test_db, &world.a).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let before = deep(&db, &member).await?;
    // Whatever gives pages asks about this table, and what gives spaces does not.
    let mut tx = test_db.pool().begin().await?;
    sqlx::query("LOCK TABLE databases IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *tx)
        .await?;
    let change = async {
        test_db.until_waiting(1).await?;
        sqlx::query("UPDATE pages SET title = 'Changed' WHERE id = $1")
            .bind(there.child.0)
            .execute(&mut *tx)
            .await?;
        Ok(tx.commit().await?)
    };
    let (read, ()) = tokio::try_join!(deep(&db, &member), change)?;
    assert_eq!(read, before);
    let after = deep(&db, &member).await?;
    assert!(lines(&after).contains(&"    Changed 1".to_owned()));
    test_db.close().await
}
