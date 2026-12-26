//! Every way to go from one kind of list to another, against a walk from the top in Rust.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context as _, Result};
use sqlx::PgPool;
use zettel_api::{AccessLevel, AccessListId, Grantee, ParentRef};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Fixture, TestSpace, Tree};

use super::*;
use crate::write::tests::{scope, world};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Inherited,
    Extended,
    Restricted,
}

const KINDS: [Kind; 3] = [Kind::Inherited, Kind::Extended, Kind::Restricted];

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
}

async fn pages(db: &TestDb, workspace: &Fixture, kind: Kind) -> Result<Pages> {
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
        Kind::Inherited => {}
        Kind::Extended => {
            tree.extend(root).await?;
        }
        Kind::Restricted => {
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

/// The stored tree, checked against the rule that a page has the nearest list on its way up, and an
/// extending list adds to the nearest one above it. Returns the list of each page.
async fn checked(pool: &PgPool, space: TestSpace) -> Result<BTreeMap<PageId, AccessListId>> {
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
    for row in &rows {
        assert_eq!(
            row.access_list_id,
            nearest(Some(row.id)),
            "the list of a page"
        );
        if let Some(above) = row.inherits_from {
            assert_eq!(above, nearest(row.parent_id), "what a list adds to");
        }
    }
    let lists = rows
        .iter()
        .map(|row| (PageId(row.id), AccessListId(row.access_list_id)));
    Ok(lists.collect())
}

/// Stores the list that `to` needs, as whoever calls `relabel` does.
async fn write_own_list(tx: &mut WorkspaceTx, page: &LivePage, to: PageList) -> Result<()> {
    let (own, parent) = match to {
        PageList::Inherited(_) => return Ok(()),
        PageList::Extended { own, parent } => (own, Some(parent.0)),
        PageList::Restricted(own) => (own, None),
    };
    sqlx::query(
        "INSERT INTO access_lists (workspace_id, id, space_id, page_id, inherits_from)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (workspace_id, id) DO UPDATE SET inherits_from = $5",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(own.0)
    .bind(page.space_id().0)
    .bind(page.page_id().0)
    .bind(parent)
    .execute(tx.conn())
    .await?;
    Ok(())
}

fn own_list(list: PageList) -> Option<AccessListId> {
    match list {
        PageList::Inherited(_) => None,
        PageList::Extended { own, .. } | PageList::Restricted(own) => Some(own),
    }
}

/// Goes from one kind to another, in place or together with a move, and returns what `relabel` did.
async fn change(from: Kind, to: Kind, moved: bool) -> Result<()> {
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
    let own = own_list(old).unwrap_or_else(AccessListId::generate);
    let new = match to {
        Kind::Inherited => PageList::Inherited(above),
        Kind::Extended => PageList::Extended { own, parent: above },
        Kind::Restricted => PageList::Restricted(own),
    };
    write_own_list(&mut tx, &root, new).await?;
    let changed = relabel(&mut tx, &mut root, new).await?;
    assert_eq!(root.list(), new, "{what}");
    if to == Kind::Inherited {
        sqlx::query("DELETE FROM access_lists WHERE page_id = $1")
            .bind(pages.root.0)
            .execute(tx.conn())
            .await?;
    }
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
        .iter()
        .filter(|(page, list)| after.get(page) != Some(list))
        .map(|(page, _)| *page)
        .collect();
    assert_eq!(returned, differ, "{what}");
    if old.effective() == new.effective() {
        assert!(changed.is_empty(), "{what}");
    } else {
        assert_eq!(returned, pages.with_root, "{what}");
    }
    test_db.close().await
}

#[tokio::test]
async fn from_every_kind_of_list_to_every_other() -> Result<()> {
    for from in KINDS {
        for to in KINDS {
            for moved in [false, true] {
                change(from, to, moved).await?;
            }
        }
    }
    Ok(())
}
