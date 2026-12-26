//! What a reader learns about a page, and what they do not.

use anyhow::{Context as _, Result};
use zettel_api::{AccessLevel, Grantee, PageId, Placement, SharingMode};
use zettel_db::{DbError, PageList, PagePlace, Refusal};
use zettel_test_support::fixtures::{PageWorld, Tree};

use crate::support::{run, scope, world};

fn refusal<T: std::fmt::Debug>(result: Result<T, DbError>) -> Result<Refusal> {
    match result {
        Err(DbError::Refused(refusal)) => Ok(refusal),
        other => anyhow::bail!("not refused: {other:?}"),
    }
}

#[tokio::test]
async fn a_page_says_where_it_is_and_which_list_it_has() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let team = pages.team.list;
    let below = |parent_id| Placement::Child { parent_id };
    let extended = PageList::Extended {
        own: pages.extended_list,
        parent: team,
    };
    let restricted = PageList::Restricted(pages.restricted_list);
    for (page, list, placement, level) in [
        (
            pages.root,
            PageList::Inherited(team),
            Placement::Root,
            AccessLevel::Edit,
        ),
        (
            pages.child,
            PageList::Inherited(team),
            below(pages.root),
            AccessLevel::Edit,
        ),
        (
            pages.extended,
            extended,
            below(pages.root),
            AccessLevel::Edit,
        ),
        (
            pages.restricted,
            restricted,
            below(pages.child),
            AccessLevel::Full,
        ),
    ] {
        let access = db.page_access(&member, page, AccessLevel::View).await?;
        assert_eq!((access.page_id(), access.list()), (page, list));
        assert_eq!((access.placement(), access.level()), (placement, level));
        assert_eq!(access.space_id(), Some(pages.team.id));
        assert_eq!(access.place(), PagePlace::Live);
        assert_eq!(access.scope().user_id(), world.a.member.id);
    }
    assert_eq!(extended.mode(), SharingMode::Extended);

    for page in [pages.trashed, pages.trashed_child] {
        let access = db.page_access(&member, page, AccessLevel::Edit).await?;
        let root = pages.trashed;
        assert_eq!(access.place(), PagePlace::InTrash { root });
    }
    test_db.close().await
}

#[tokio::test]
async fn a_space_and_a_parent_that_the_reader_cannot_see_are_not_named() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let shared = db
        .page_access(&member, pages.shared, AccessLevel::Edit)
        .await?;
    assert_eq!(
        (shared.space_id(), shared.placement()),
        (None, Placement::Root)
    );

    let guest = scope(&db, &world.a.guest, world.a.id).await?;
    let extended = db
        .page_access(&guest, pages.extended, AccessLevel::View)
        .await?;
    assert_eq!(extended.space_id(), None);
    assert_eq!(extended.placement(), Placement::Detached);
    assert_eq!(extended.level(), AccessLevel::Comment);

    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let shared = db
        .page_access(&admin, pages.shared, AccessLevel::Full)
        .await?;
    assert_eq!(shared.space_id(), Some(pages.closed.id));
    test_db.close().await
}

#[tokio::test]
async fn a_hidden_page_an_unknown_one_and_a_foreign_one_are_the_same() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = PageWorld::create(&test_db, &world.a).await?;
    let b = PageWorld::create(&test_db, &world.b).await?;
    // Owns both workspaces, and may edit `b.root`.
    let both = scope(&db, &world.both, world.a.id).await?;
    for page in [
        a.restricted,
        a.shared,
        a.diary,
        a.orphaned,
        b.root,
        PageId::generate(),
        PageId(world.a.id.0),
    ] {
        for need in [AccessLevel::View, AccessLevel::Full] {
            let refused = refusal(db.page_access(&both, page, need).await)?;
            assert_eq!(refused, Refusal::NO_PAGE);
        }
    }
    let refused = refusal(db.page_access(&both, a.root, AccessLevel::Full).await)?;
    assert_eq!(refused, Refusal::LEVEL_TOO_LOW);
    test_db.close().await
}

/// A request that began before keeps its `Scope`, but not what it could read.
#[tokio::test]
async fn what_a_scope_says_about_the_role_does_not_count() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let level = async |page| -> Result<Option<AccessLevel>> {
        match db.page_access(&admin, page, AccessLevel::View).await {
            Ok(access) => Ok(Some(access.level())),
            Err(DbError::Refused(Refusal::NO_PAGE)) => Ok(None),
            Err(other) => Err(other).context("not refused"),
        }
    };
    assert_eq!(level(pages.root).await?, Some(AccessLevel::Edit));
    assert_eq!(level(pages.shared).await?, Some(AccessLevel::Full));

    let demote = "UPDATE memberships SET role = 'guest' WHERE user_id = $1";
    run(test_db.pool(), demote, &world.a.admin).await?;
    assert_eq!(level(pages.root).await?, None, "everyone is without guests");
    assert_eq!(level(pages.shared).await?, Some(AccessLevel::Edit));

    let remove = "DELETE FROM memberships WHERE user_id = $1";
    run(test_db.pool(), remove, &world.a.admin).await?;
    assert_eq!(level(pages.shared).await?, None);
    let lists = db.readable_lists(&admin).await?;
    assert_eq!(lists.level(pages.closed.list), None);
    test_db.close().await
}

/// The foreign keys see to it that only members are on a list or in a group. If one were lost, the
/// query itself would still let nobody in.
#[tokio::test]
async fn a_grant_to_somebody_who_is_no_member_gives_nothing() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let tree = Tree::new(&test_db, &world.a);
    let group_id = world.a.group;
    tree.grant(
        pages.closed.list,
        Grantee::Group { group_id },
        AccessLevel::Full,
    )
    .await?;
    let read = db.page_access(&member, pages.shared, AccessLevel::Full);
    assert_eq!(read.await?.space_id(), Some(pages.closed.id));

    sqlx::raw_sql(
        "ALTER TABLE access_grants DROP CONSTRAINT access_grants_member_fkey;
         ALTER TABLE group_members DROP CONSTRAINT group_members_member_fkey",
    )
    .execute(test_db.pool())
    .await?;
    let remove = "DELETE FROM memberships WHERE user_id = $1";
    run(test_db.pool(), remove, &world.a.member).await?;
    for page in [pages.root, pages.shared, pages.restricted, pages.diary] {
        let read = db.page_access(&member, page, AccessLevel::View).await;
        assert_eq!(refusal(read)?, Refusal::NO_PAGE);
    }
    test_db.close().await
}
