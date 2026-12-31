//! A new position is found from the two pages that it goes between. Here it is compared with what reading every
//! page of the place gives, step by step, in places with pages that are hidden, in the trash or without room.

use anyhow::{Context as _, Result, bail};
use proptest::prelude::*;
use proptest::sample::Index;
use proptest::strategy::ValueTree as _;
use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};
use zettel_api::{AccessChangeConsent, AccessLevel, MovePages, PageTitle, ParentRef};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{PageWorld, Tree};
use zettel_test_support::looked_at;

use super::*;
use crate::editor::EditedBy;
use crate::tree::create::{Draft, insert};
use crate::write::tests::{scope, world};
use crate::{Db, Scope};

/// The page that an order names.
#[derive(Debug, Clone, Copy)]
enum Named {
    /// One that is there, but for the page that moves, hidden or not.
    InPlace(Index),
    /// One that is mostly somewhere else.
    Anywhere(Index),
    This(PageId),
}

/// All that a new position depends on. Numbers are cut to what there is.
#[derive(Debug, Clone, Copy)]
struct Step {
    who: Index,
    place: Index,
    order: Order<Named>,
    /// The page that goes there. `None` is a new one.
    moving: Option<Index>,
}

fn steps() -> impl Strategy<Value = Vec<Step>> {
    let named = || {
        prop_oneof![
            8 => any::<Index>().prop_map(Named::InPlace),
            3 => any::<Index>().prop_map(Named::Anywhere),
            1 => any::<u128>().prop_map(|id| Named::This(PageId(uuid::Uuid::from_u128(id)))),
        ]
    };
    let order = prop_oneof![
        1 => Just(Order::First),
        1 => Just(Order::Last),
        2 => named().prop_map(Order::Before),
        2 => named().prop_map(Order::After),
    ];
    let step = (
        any::<Index>(),
        any::<Index>(),
        order,
        prop::option::of(any::<Index>()),
    );
    let step = step.prop_map(|(who, place, order, moving)| Step {
        who,
        place,
        order,
        moving,
    });
    prop::collection::vec(step, 300)
}

fn asked(order: Order<Named>, siblings: &[Other], all: &[PageId]) -> PageOrder {
    let page = |named| match named {
        Named::InPlace(index) if !siblings.is_empty() => index.get(siblings).id,
        Named::InPlace(index) | Named::Anywhere(index) => *index.get(all),
        Named::This(page) => page,
    };
    match order {
        Order::First => PageOrder::First,
        Order::Last => PageOrder::Last,
        Order::Before(named) => PageOrder::Before {
            page_id: page(named),
        },
        Order::After(named) => PageOrder::After {
            page_id: page(named),
        },
    }
}

/// How often each thing was compared, so that a test that finds nothing to compare fails.
#[derive(Debug, Clone, Copy, Default)]
struct Tally {
    found: usize,
    refused: usize,
    renumbered: usize,
    within_its_place: usize,
}

struct Run<'a> {
    db: &'a Db,
    /// Every page that there is.
    all: Vec<PageId>,
    tally: Tally,
}

impl Run<'_> {
    /// Asks for a position in both ways, and puts the page there.
    async fn step(
        &mut self,
        who: &Scope,
        parent: ParentRef,
        (order, moving): (Order<Named>, Option<PageId>),
    ) -> Result<()> {
        let mut tx = self.db.write_in(who).await?;
        let container = match tx.container(parent, AccessLevel::View).await {
            Ok(container) => container,
            Err(DbError::Refused(_)) => return Ok(()),
            Err(failed) => return Err(failed.into()),
        };
        let moving = match moving {
            None => None,
            Some(page) => match tx.live_page(page, AccessLevel::View).await {
                Ok(page) => Some(page),
                Err(DbError::Refused(_)) => return Ok(()),
                Err(failed) => return Err(failed.into()),
            },
        };
        let mut others = siblings(&mut tx, &container).await?;
        others.retain(|other| Some(other.id) != moving.as_ref().map(LivePage::page_id));
        let order = asked(order, &others, &self.all);

        let by_all = place(&others, order, not_there(order.into()));
        let found = match &moving {
            None => position_in(&mut tx, &container, order).await,
            Some(page) => {
                let found = positions_in(&mut tx, &container, order, &[page]).await;
                found.and_then(the_only)
            }
        };
        let (by_all, position) = match (by_all, found) {
            (Ok(by_all), Ok(position)) => (by_all, position),
            (Err(DbError::Refused(by_all)), Err(DbError::Refused(refused))) => {
                assert_eq!(refused, by_all, "{order:?}");
                self.tally.refused += 1;
                return Ok(());
            }
            (by_all, found) => bail!("{order:?} gives {found:?}, and among all {by_all:?}"),
        };
        assert_eq!(position, by_all.position, "{order:?}");
        self.tally.found += 1;
        self.tally.renumbered += usize::from(!by_all.renumbered.is_empty());

        let expected = if by_all.renumbered.is_empty() {
            others.into_iter().map(|it| (it.id, it.position)).collect()
        } else {
            by_all.renumbered
        };
        let mut now = siblings(&mut tx, &container).await?;
        now.retain(|other| Some(other.id) != moving.as_ref().map(LivePage::page_id));
        let now: Vec<_> = now.into_iter().map(|it| (it.id, it.position)).collect();
        assert_eq!(now, expected, "the others after {order:?}");

        self.put(tx, &container, (moving, position)).await
    }

    /// Stores a new page, or one that only gets another position. One that comes from somewhere else stays there.
    async fn put(
        &mut self,
        mut tx: WorkspaceTx,
        container: &Container,
        (moving, position): (Option<LivePage>, Position),
    ) -> Result<()> {
        match moving {
            None => {
                let id = PageId::generate();
                let draft = Draft {
                    id,
                    position: &position,
                    title: &PageTitle::try_from("New".to_owned())?,
                    icon: None,
                };
                insert(&mut tx, container, draft, EditedBy::Caller).await?;
                self.all.push(id);
            }
            Some(page)
                if (page.space_id(), page.parent_id())
                    == (container.space_id(), container.parent_id()) =>
            {
                sqlx::query("UPDATE pages SET position = $2 WHERE id = $1")
                    .bind(page.page_id().0)
                    .bind(position.as_str())
                    .execute(tx.conn())
                    .await?;
                self.tally.within_its_place += 1;
            }
            Some(_from_elsewhere) => {}
        }
        tx.commit().await?;
        Ok(())
    }
}

/// A page with four below it: one is hidden from everybody, and one is in the trash.
async fn folder(tree: Tree<'_>, parent: ParentRef) -> Result<(PageId, [PageId; 4])> {
    let folder = tree.page(parent, "Folder").await?;
    let below = ParentRef::Page { page_id: folder };
    let mut pages = [folder; 4];
    for page in &mut pages {
        *page = tree.page(below, "In it").await?;
    }
    let [_, hidden, trashed, _] = pages;
    tree.restrict(hidden).await?;
    tree.trash(trashed).await?;
    Ok((folder, pages))
}

/// Leaves little room between the first page of a place, which has `a0`, and this one.
async fn come_close(test_db: &TestDb, page: PageId, zeros: usize) -> Result<()> {
    let position = format!("a0{}1", "0".repeat(zeros));
    test_db
        .run(
            "UPDATE pages SET position = $2 WHERE id = $1::uuid",
            &[&page.0.to_string(), &position],
        )
        .await?;
    Ok(())
}

#[tokio::test]
async fn the_two_pages_beside_it_give_the_same_position_as_all_of_them() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let tree = Tree::new(&test_db, &world.a);
    let (folder, in_it) = folder(tree, pages.team.top()).await?;
    let below = |page_id| ParentRef::Page { page_id };
    let mut people = Vec::new();
    for person in [&world.a.owner, &world.a.admin, &world.a.member] {
        people.push(scope(&db, person, world.a.id).await?);
    }
    let [owner, ..] = people.as_slice() else {
        bail!("there is nobody");
    };
    let mut all = vec![
        folder,
        pages.root,
        pages.child,
        pages.restricted,
        pages.extended,
        pages.trashed,
        pages.orphaned,
        pages.shared,
        pages.diary,
    ];
    all.extend(in_it);
    let mut run = Run {
        db: &db,
        all,
        tally: Tally::default(),
    };

    // Always into the same gap, between the first page of a place and one that is in the trash, or hidden, until there
    // is no room in it.
    for (place, first, second) in [
        (pages.team.top(), pages.root, pages.trashed),
        (below(folder), in_it[0], in_it[1]),
    ] {
        come_close(&test_db, second, 60).await?;
        let before = run.tally.renumbered;
        let order = Order::After(Named::This(first));
        for _ in 0..12 {
            run.step(owner, place, (order, None)).await?;
        }
        assert!(run.tally.renumbered > before, "there was room in {place:?}");
    }

    let places = [
        pages.team.top(),
        pages.empty.top(),
        pages.closed.top(),
        below(folder),
        below(pages.root),
    ];
    let rng = TestRng::from_seed(RngAlgorithm::ChaCha, &[0; 32]);
    let mut runner = TestRunner::new_with_rng(Config::default(), rng);
    let steps = steps().new_tree(&mut runner);
    let steps = steps.map_err(|why| anyhow::anyhow!("{why}"))?.current();
    for step in steps {
        let moving = step.moving.map(|page| *page.get(&run.all));
        let (who, place) = (step.who.get(&people), *step.place.get(&places));
        let done = run.step(who, place, (step.order, moving)).await;
        done.with_context(|| format!("{step:?}"))?;
    }
    let tally = run.tally;
    let Tally {
        found,
        refused,
        renumbered,
        within_its_place,
    } = tally;
    assert!(
        found > 80 && refused > 15 && renumbered > 1 && within_its_place > 5,
        "{tally:?} proves little"
    );
    test_db.close().await
}

/// In a full gap everything gets a new position, also those of the pages that move that are there already: until they are
/// put where they go, each has a position that another one gets.
#[tokio::test]
async fn several_pages_go_into_a_gap_without_room() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let tree = Tree::new(&test_db, &world.a);
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let top = pages.empty.top();
    let mut there = Vec::new();
    for title in ["first", "second", "third", "fourth"] {
        there.push(tree.page(top, title).await?);
    }
    let [first, second, third, fourth] = there[..] else {
        bail!("not four pages");
    };
    come_close(&test_db, second, LONGEST - 3).await?;
    let to = MovePages {
        page_ids: vec![fourth, pages.child, third],
        parent_page_id: None,
        space_id: None,
        before_page_id: None,
        after_page_id: Some(first),
        position: None,
        access_change: AccessChangeConsent::Accept,
    };
    db.move_pages(&owner, &to.try_into()?).await?;

    let mut tx = db.write_in(&owner).await?;
    let container = tx.container(top, AccessLevel::View).await?;
    let now = siblings(&mut tx, &container).await?;
    drop(tx);
    let now: Vec<_> = now.into_iter().map(|it| (it.id, it.position)).collect();
    let order = [first, fourth, pages.child, third, second];
    let expected: Vec<_> = order.into_iter().zip(sequence(order.len())?).collect();
    assert_eq!(now, expected);
    test_db.close().await
}

/// Whoever puts a page somewhere holds up all who write in the workspace, so it is not to take longer where there are
/// many: below a page, or at the top of a space, whatever is at the top of the others.
#[tokio::test]
async fn the_ends_of_a_place_are_found_without_looking_at_the_rest() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    for parent in [None, Some(pages.child)] {
        sqlx::query(
            "INSERT INTO pages (workspace_id, id, space_id, parent_id, position, access_list_id, title)
             SELECT $1, uuidv7(), $2, $3, 'z' || lpad(n::text, 8, '0') || '1', $4, 'One of many'
               FROM generate_series(1, 2000) AS n",
        )
        .bind(world.a.id.0)
        .bind(pages.team.id.0)
        .bind(parent.map(|page: PageId| page.0))
        .bind(pages.team.list.0)
        .execute(&db.pool)
        .await?;
    }
    // Postgres counts by itself when it has a moment, and the plan would depend on whether it had one.
    sqlx::query("ANALYZE pages").execute(&db.pool).await?;
    let places = [
        (pages.team.id, None),
        (pages.team.id, Some(pages.child)),
        (pages.closed.id, None),
    ];
    for (space, parent) in places {
        for sql in [
            concat!("EXPLAIN (ANALYZE, FORMAT JSON) ", nearest!("", "")),
            concat!("EXPLAIN (ANALYZE, FORMAT JSON) ", nearest!("", "DESC")),
        ] {
            let plan = as_reader::<(serde_json::Value,)>(sql, &owner)
                .bind(space.0)
                .bind(parent.map(|page| page.0))
                .bind(Vec::<uuid::Uuid>::new());
            let (plan,) = plan.fetch_one(&db.pool).await?;
            let work = looked_at(plan.pointer("/0/Plan").context("no plan")?);
            // The page that was found, once for each step of the plan.
            assert!(
                (1.0..10.0).contains(&work),
                "{work} in {space:?}, {parent:?}"
            );
            // Postgres does not count what an index passes over, as the other one would do with the top of other spaces.
            let is_at_the_top = plan.to_string().contains("\"pages_at_the_top\"");
            assert!(parent.is_some() || is_at_the_top, "{plan}");
        }
    }
    test_db.close().await
}
