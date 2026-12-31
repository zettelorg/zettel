//! The rows of a database are not in the tree: they can be many, and the database lists them.

use std::collections::BTreeSet;

use anyhow::{Context as _, Result};
use zettel_api::{AccessLevel, Grantee, PageId, PageKind, PageNode, PartOf, Placement};
use zettel_db::{Db, PageIds, Scope};
use zettel_test_support::fixtures::{DatabaseWorld, PageWorld, Tree};

use crate::support::{scope, world};

async fn nodes(db: &Db, reader: &Scope) -> Result<Vec<PageNode>> {
    let part = db.tree_page(reader, PartOf::default()).await?;
    assert_eq!(part.next, None);
    Ok(part.items)
}

async fn ids(db: &Db, reader: &Scope) -> Result<BTreeSet<PageId>> {
    let nodes = nodes(db, reader).await?;
    Ok(nodes.iter().map(|node| node.id).collect())
}

#[tokio::test]
async fn whoever_reads_a_database_gets_it_without_its_rows() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let pages = PageWorld::create(&test_db, a).await?;
    let (member, admin, guest) = (
        scope(&db, &a.member, a.id).await?,
        scope(&db, &a.admin, a.id).await?,
        scope(&db, &a.guest, a.id).await?,
    );
    let (mut of_member, mut of_admin, mut of_guest) = (
        ids(&db, &member).await?,
        ids(&db, &admin).await?,
        ids(&db, &guest).await?,
    );
    let made = DatabaseWorld::create(&test_db, a, &pages).await?;

    // Each of them gets the databases that they can open, and no row of one: not `seeds`, not the row that is
    // the member's alone, not the one in the trash.
    of_member.extend([made.tasks, made.reading]);
    of_admin.extend([made.tasks, made.reading, made.ledger]);
    of_guest.insert(made.reading);
    assert_eq!(ids(&db, &member).await?, of_member);
    assert_eq!(ids(&db, &admin).await?, of_admin);
    assert_eq!(ids(&db, &guest).await?, of_guest);

    // A node says which of the two it is, and a database is where a page would be.
    let tree = nodes(&db, &member).await?;
    let at = |page| tree.iter().find(|node| node.id == page);
    let tasks = at(made.tasks).context("the member edits it")?;
    let below_child = Placement::Child {
        parent_id: pages.child,
    };
    assert_eq!(
        (tasks.kind, tasks.placement()),
        (PageKind::Database, below_child)
    );
    let others = tree.iter().filter(|node| node.kind == PageKind::Database);
    assert_eq!(others.count(), 2);

    // A row is a page all the same: whoever names it gets its node.
    let rows = PageIds::try_from(vec![made.seeds, made.payroll, made.novel])?;
    let found = db.pages_by_id(&member, &rows).await?;
    assert!(found.iter().all(|node| node.kind == PageKind::Page));
    let found: BTreeSet<_> = found.iter().map(|node| node.id).collect();
    assert_eq!(
        found,
        BTreeSet::from([made.seeds, made.payroll, made.novel])
    );
    let found = db.pages_by_id(&guest, &rows).await?;
    assert_eq!(
        found.iter().map(|node| node.id).collect::<Vec<_>>(),
        [made.novel]
    );
    test_db.close().await
}

/// An export takes every page, and a row is one: the walk for it has what the tree has and the rows that the
/// reader can open, and nothing else.
#[tokio::test]
async fn the_walk_over_every_page_has_the_rows_that_the_tree_leaves_out() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let pages = PageWorld::create(&test_db, a).await?;
    let made = DatabaseWorld::create(&test_db, a, &pages).await?;
    for (person, rows) in [
        (
            &a.member,
            vec![made.seeds, made.beds, made.payroll, made.novel],
        ),
        (&a.guest, vec![made.novel]),
    ] {
        let reader = scope(&db, person, a.id).await?;
        let part = db.every_page(&reader, PartOf::default()).await?;
        assert_eq!(part.next, None);
        let every: BTreeSet<_> = part.items.iter().map(|node| node.id).collect();
        let mut expected = ids(&db, &reader).await?;
        expected.extend(rows);
        assert_eq!(every, expected);
        // Not the row in the trash.
        assert!(!every.contains(&made.dropped));
    }
    test_db.close().await
}

/// Somebody who was given one row finds it where a page is that is shared with them. That it is not there
/// would say nothing, and the tree is the only place where they see it.
#[tokio::test]
async fn a_row_of_a_database_that_its_reader_cannot_open_stays_in_the_tree() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let pages = PageWorld::create(&test_db, a).await?;
    let made = DatabaseWorld::create(&test_db, a, &pages).await?;
    let guest = scope(&db, &a.guest, a.id).await?;
    let before = ids(&db, &guest).await?;
    assert!(!before.contains(&made.payroll));
    let user = Grantee::User {
        user_id: a.guest.id,
    };
    let tree = Tree::new(&test_db, a);
    tree.grant(made.payroll_list, user, AccessLevel::View)
        .await?;

    let now = nodes(&db, &guest).await?;
    let row = now.iter().find(|node| node.id == made.payroll);
    let row = row.context("it is shared with the guest")?;
    assert_eq!(
        (row.kind, row.placement(), row.in_space_id, &row.sort_key),
        (PageKind::Page, Placement::Detached, None, &None)
    );
    let all: BTreeSet<_> = now.iter().map(|node| node.id).collect();
    assert_eq!(all.len(), before.len() + 1);
    // Nothing names the database, its space or its other rows.
    let shown = format!("{now:?}");
    for hidden in [made.tasks, made.seeds, made.beds, pages.child] {
        assert!(
            !shown.contains(&hidden.0.to_string()),
            "{hidden:?}: {shown}"
        );
    }

    // Once they can open the database, the row is one of its rows, as for everybody.
    tree.grant(pages.team.list, user, AccessLevel::View).await?;
    let now = ids(&db, &guest).await?;
    assert!(now.contains(&made.tasks) && !now.contains(&made.payroll));
    assert!(!now.contains(&made.seeds));
    test_db.close().await
}
