//! Every way to go from one kind of list to another, against a walk from the top in Rust.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context as _, Result};
use sqlx::PgPool;
use tokio::task::JoinSet;
use zettel_api::{AccessLevel, AccessListId, Grantee, ParentRef, SharingMode};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Fixture, TestSpace, Tree};

use super::*;
use crate::Db;
use crate::write::tests::{A_MOMENT, scope, world};

const MODES: [SharingMode; 3] = [
    SharingMode::Inherited,
    SharingMode::Extended,
    SharingMode::Restricted,
];

/// ```text
/// home
///   root          of the kind under test
///     plain
///       deep
///     gone        in the trash
///     adding      extends
///       below_adding
///     closed      stands alone
///       below_closed
/// elsewhere       extends, so moving there changes the list
/// ```
struct Pages {
    space: TestSpace,
    root: PageId,
    elsewhere: PageId,
    elsewhere_list: AccessListId,
    /// Those that go with `root`.
    with_root: BTreeSet<PageId>,
    closed: PageId,
}

async fn pages(db: &TestDb, workspace: &Fixture, kind: SharingMode) -> Result<Pages> {
    let tree = Tree::new(db, workspace);
    let below = |page_id| ParentRef::Page { page_id };
    let space = tree.team_space("General").await?;
    tree.grant(space.list, Grantee::Everyone, AccessLevel::Edit)
        .await?;
    let home = tree.page(space.top(), "home").await?;
    let elsewhere = tree.page(space.top(), "elsewhere").await?;
    let elsewhere_list = tree.extend(elsewhere).await?;
    let root = tree.page(below(home), "root").await?;
    match kind {
        SharingMode::Inherited => {}
        SharingMode::Extended => {
            tree.extend(root).await?;
        }
        SharingMode::Restricted => {
            let list = tree.restrict(root).await?;
            tree.grant(list, Grantee::Everyone, AccessLevel::Edit)
                .await?;
        }
    }
    let plain = tree.page(below(root), "plain").await?;
    let deep = tree.page(below(plain), "deep").await?;
    let gone = tree.page(below(root), "gone").await?;
    tree.trash(gone).await?;
    let adding = tree.page(below(root), "adding").await?;
    tree.extend(adding).await?;
    tree.page(below(adding), "below_adding").await?;
    let closed = tree.page(below(root), "closed").await?;
    tree.restrict(closed).await?;
    tree.page(below(closed), "below_closed").await?;
    Ok(Pages {
        space,
        root,
        elsewhere,
        elsewhere_list,
        with_root: BTreeSet::from([root, plain, deep, gone]),
        closed,
    })
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    parent_id: Option<Uuid>,
    access_list_id: Uuid,
    own_list: Option<Uuid>,
    inherits_from: Option<Uuid>,
}

/// What is stored about every page.
#[derive(Debug, Default)]
struct Stored {
    lists: BTreeMap<PageId, AccessListId>,
    /// The pages whose own list stands alone. If one began to add to another list, whoever is on that
    /// one could open it.
    alone: BTreeSet<PageId>,
}

/// The stored tree, checked against the rule that a page has the nearest list on its way up, and an
/// extending list adds to the nearest one above it.
async fn checked(pool: &PgPool, space: TestSpace) -> Result<Stored> {
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT p.id, p.parent_id, p.access_list_id, l.id AS own_list, l.inherits_from
           FROM pages p LEFT JOIN access_lists l ON l.page_id = p.id",
    )
    .fetch_all(pool)
    .await?;
    let by_id: BTreeMap<Uuid, &Row> = rows.iter().map(|row| (row.id, row)).collect();
    let nearest = |mut page: Option<Uuid>| {
        while let Some(row) = page.and_then(|id| by_id.get(&id)) {
            if let Some(own) = row.own_list {
                return own;
            }
            page = row.parent_id;
        }
        space.list.0
    };
    let mut stored = Stored::default();
    for row in &rows {
        let nearest_list = nearest(Some(row.id));
        assert_eq!(row.access_list_id, nearest_list, "the list of a page");
        match row.inherits_from {
            Some(above) => assert_eq!(above, nearest(row.parent_id), "what a list adds to"),
            None if row.own_list.is_some() => {
                stored.alone.insert(PageId(row.id));
            }
            None => {}
        }
        let list = AccessListId(row.access_list_id);
        stored.lists.insert(PageId(row.id), list);
    }
    Ok(stored)
}

fn own_list(list: PageList) -> Option<AccessListId> {
    match list {
        PageList::Inherited(_) => None,
        PageList::Extended { own, .. } | PageList::Restricted(own) => Some(own),
    }
}

/// Goes from one kind to another, in place or together with a move, and returns what `relabel` did.
async fn change(from: SharingMode, to: SharingMode, moved: bool) -> Result<()> {
    let what = format!("{from:?} to {to:?}, moved: {moved}");
    let (test_db, world, db) = world().await?;
    let pages = pages(&test_db, &world.a, from).await?;
    let before = checked(test_db.pool(), pages.space).await?;

    let mut tx = db
        .write_in(&scope(&db, &world.a.owner, world.a.id).await?)
        .await?;
    let mut root = tx.live_page(pages.root, AccessLevel::Edit).await?;
    let old = root.list();
    let above = if moved {
        sqlx::query("UPDATE pages SET parent_id = $2 WHERE id = $1")
            .bind(pages.root.0)
            .bind(pages.elsewhere.0)
            .execute(tx.conn())
            .await?;
        pages.elsewhere_list
    } else {
        pages.space.list
    };
    let changed = relabel(&mut tx, &mut root, to).await?;
    let new = root.list();
    assert_eq!(new.mode(), to, "{what}");
    match new {
        PageList::Inherited(list) => assert_eq!(list, above, "{what}"),
        PageList::Extended { parent, .. } => assert_eq!(parent, above, "{what}"),
        PageList::Restricted(_) => {}
    }
    if let (Some(before), Some(after)) = (own_list(old), own_list(new)) {
        assert_eq!(
            before, after,
            "{what}: whoever was on the list is on it still"
        );
    }
    sqlx::query(
        "INSERT INTO access_grants (workspace_id, access_list_id, level) VALUES ($1, $2, 10)
         ON CONFLICT DO NOTHING",
    )
    .bind(world.a.id.0)
    .bind(new.effective().0)
    .execute(tx.conn())
    .await?;
    // What the value says is what is stored.
    let again = tx.live_page(pages.root, AccessLevel::View).await;
    assert_eq!(again.map(|page| page.list()).ok(), Some(new), "{what}");
    // Only now does Postgres check that every list and page points at something.
    tx.commit().await.with_context(|| what.clone())?;

    let after = checked(test_db.pool(), pages.space).await?;
    let returned: BTreeSet<PageId> = changed.iter().copied().collect();
    assert_eq!(
        returned.len(),
        changed.len(),
        "{what}: a page is there twice"
    );
    let differ: BTreeSet<PageId> = before
        .lists
        .iter()
        .filter(|(page, list)| after.lists.get(page) != Some(list))
        .map(|(page, _)| *page)
        .collect();
    assert_eq!(returned, differ, "{what}");
    let mut alone = BTreeSet::from([pages.closed]);
    if to == SharingMode::Restricted {
        alone.insert(pages.root);
    }
    assert_eq!(after.alone, alone, "{what}");
    let own: Option<Uuid> = sqlx::query_scalar("SELECT id FROM access_lists WHERE page_id = $1")
        .bind(pages.root.0)
        .fetch_optional(test_db.pool())
        .await?;
    assert_eq!(
        own.map(AccessListId),
        own_list(new),
        "{what}: the stored list"
    );
    if old.effective() == new.effective() {
        assert!(changed.is_empty(), "{what}");
    } else {
        assert_eq!(returned, pages.with_root, "{what}");
    }
    test_db.close().await
}

#[tokio::test]
async fn from_every_kind_of_list_to_every_other() -> Result<()> {
    for from in MODES {
        for to in MODES {
            for moved in [false, true] {
                change(from, to, moved).await?;
            }
        }
    }
    Ok(())
}

/// Two people at once, each through a server of their own: one restricts a page while the other
/// shares one below it. The second must add to the new list and not to the old one, which would let
/// everybody in again.
#[tokio::test]
async fn sharing_a_page_while_the_one_above_is_restricted() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let tree = Tree::new(&test_db, &world.a);
    let space = tree.team_space("General").await?;
    tree.grant(space.list, Grantee::Everyone, AccessLevel::Full)
        .await?;
    let above = tree.page(space.top(), "above").await?;
    let page = tree
        .page(ParentRef::Page { page_id: above }, "page")
        .await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;

    let mut first = db.write_in(&owner).await?;
    let mut restricted = first.live_page(above, AccessLevel::Full).await?;
    let mut second = JoinSet::new();
    second.spawn({
        let db = Db::from_pool(test_db.pool().clone());
        async move {
            let mut tx = db.write_in(&member).await?;
            let mut page = tx.live_page(page, AccessLevel::Full).await?;
            relabel(&mut tx, &mut page, SharingMode::Extended).await?;
            tx.commit().await?;
            anyhow::Ok(page.list().effective())
        }
    });
    tokio::time::sleep(A_MOMENT).await;
    assert!(second.try_join_next().is_none(), "it did not wait");
    let changed = relabel(&mut first, &mut restricted, SharingMode::Restricted).await?;
    assert_eq!(changed.len(), 2);
    for user in [&world.a.owner, &world.a.member] {
        sqlx::query(
            "INSERT INTO access_grants (workspace_id, access_list_id, user_id, level)
             VALUES ($1, $2, $3, 40)",
        )
        .bind(world.a.id.0)
        .bind(restricted.list().effective().0)
        .bind(user.id.0)
        .execute(first.conn())
        .await?;
    }
    first.commit().await?;
    let own = second.join_next().await.context("no task")???;

    let stored = checked(test_db.pool(), space).await?;
    assert_eq!(stored.lists.get(&page), Some(&own));
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let read = db.page_access(&admin, page, AccessLevel::View).await;
    assert!(read.is_err(), "it is open to everyone again: {read:?}");
    test_db.close().await
}

/// What was read in one transaction may be wrong by the time of the next one.
#[tokio::test]
async fn a_page_of_another_transaction_is_not_changed() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = pages(&test_db, &world.a, SharingMode::Inherited).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let mut first = db.write_in(&owner).await?;
    let mut root = first.live_page(pages.root, AccessLevel::View).await?;
    first.commit().await?;

    let mut second = db.write_in(&owner).await?;
    let refused = relabel(&mut second, &mut root, SharingMode::Restricted).await;
    assert!(matches!(refused, Err(DbError::Internal(_))), "{refused:?}");
    assert_eq!(root.list(), PageList::Inherited(pages.space.list));
    drop(second);
    test_db.close().await
}

/// The value was read before the page above got another list, and still says the old one.
#[tokio::test]
async fn a_page_whose_list_changed_from_above_is_changed_from_what_is_stored() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let tree = Tree::new(&test_db, &world.a);
    let space = tree.team_space("General").await?;
    tree.grant(space.list, Grantee::Everyone, AccessLevel::Full)
        .await?;
    let above = tree.page(space.top(), "above").await?;
    let page = tree
        .page(ParentRef::Page { page_id: above }, "page")
        .await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let mut tx = db.write_in(&owner).await?;
    let mut page = tx.live_page(page, AccessLevel::Full).await?;
    let mut above = tx.live_page(above, AccessLevel::Full).await?;
    relabel(&mut tx, &mut above, SharingMode::Restricted).await?;
    let changed = relabel(&mut tx, &mut page, SharingMode::Extended).await?;
    assert_eq!(changed, [page.page_id()]);
    tx.commit().await?;
    let stored = checked(test_db.pool(), space).await?;
    let list = stored.lists.get(&page.page_id()).copied();
    assert_eq!(list, Some(page.list().effective()));
    test_db.close().await
}
