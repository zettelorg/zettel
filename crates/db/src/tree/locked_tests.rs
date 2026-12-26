//! Here and not in `tests/`, because only this crate can open transactions.

use anyhow::{Context as _, Result};
use sqlx::PgPool;
use tokio::task::JoinSet;
use zettel_api::{ApiErrorCode, Grantee, SharingMode};
use zettel_test_support::fixtures::{Actor, PageWorld, Tree};

use super::*;
use crate::Db;
use crate::access::list_in;
use crate::tree::relabel;
use crate::write::tests::{A_MOMENT, code, scope, world};

const FULL: AccessLevel = AccessLevel::Full;
const EDIT: AccessLevel = AccessLevel::Edit;
const VIEW: AccessLevel = AccessLevel::View;

fn refused<T>(result: Result<T, DbError>) -> Option<ApiErrorCode> {
    result.err().as_ref().and_then(code)
}

fn message<T>(result: Result<T, DbError>) -> String {
    result
        .err()
        .map(|error| error.to_string())
        .unwrap_or_default()
}

fn on_page(page_id: PageId) -> ParentRef {
    ParentRef::Page { page_id }
}

async fn run(pool: &PgPool, sql: &'static str, id: Uuid) -> Result<()> {
    let done = sqlx::query(sql).bind(id).execute(pool).await?;
    assert!(done.rows_affected() > 0, "{sql}");
    Ok(())
}

#[tokio::test]
async fn a_page_is_found_where_it_is_with_its_list() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let mut tx = db
        .write_in(&scope(&db, &world.a.member, world.a.id).await?)
        .await?;

    let shared = tx.live_page(pages.shared, EDIT).await?;
    // The member cannot open the space, but whoever changes the page has to know it.
    assert_eq!(
        (shared.space_id(), shared.parent_id()),
        (pages.closed.id, None)
    );
    let list = PageList::Extended {
        own: pages.shared_list,
        parent: pages.closed.list,
    };
    assert_eq!((shared.list(), shared.level()), (list, EDIT));
    let restricted = tx.live_page(pages.restricted, FULL).await?;
    assert_eq!(restricted.page_id(), pages.restricted);
    assert_eq!(restricted.parent_id(), Some(pages.child));
    assert_eq!(
        restricted.list(),
        PageList::Restricted(pages.restricted_list)
    );

    let trashed = tx.page_in_trash(pages.trashed_child, EDIT).await?;
    assert_eq!(
        (trashed.page_id(), trashed.root()),
        (pages.trashed_child, pages.trashed)
    );
    assert_eq!(
        (trashed.space_id(), trashed.parent_id()),
        (pages.team.id, Some(pages.trashed))
    );
    let inherited = PageList::Inherited(pages.team.list);
    assert_eq!((trashed.list(), trashed.level()), (inherited, EDIT));

    assert_eq!(
        refused(tx.live_page(pages.trashed, EDIT).await),
        Some(ApiErrorCode::PageTrashed)
    );
    assert_eq!(
        refused(tx.page_in_trash(pages.root, EDIT).await),
        Some(ApiErrorCode::Conflict)
    );
    drop(tx);
    test_db.close().await
}

#[tokio::test]
async fn a_level_that_is_too_low_is_forbidden_and_none_at_all_is_not_found() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let elsewhere = PageWorld::create(&test_db, &world.b).await?;
    let mut tx = db
        .write_in(&scope(&db, &world.both, world.a.id).await?)
        .await?;
    let forbidden = Some(ApiErrorCode::Forbidden);

    assert_eq!(refused(tx.live_page(pages.root, FULL).await), forbidden);
    assert_eq!(
        refused(tx.page_in_trash(pages.trashed, FULL).await),
        forbidden
    );
    assert_eq!(refused(tx.space(pages.team.id, FULL).await), forbidden);
    assert_eq!(
        refused(tx.container(pages.team.top(), FULL).await),
        forbidden
    );
    assert_eq!(
        refused(tx.container(on_page(pages.root), FULL).await),
        forbidden
    );

    // The level comes first: somebody who may not do it is not told what else is in the way.
    assert_eq!(refused(tx.live_page(pages.trashed, FULL).await), forbidden);
    assert_eq!(refused(tx.page_in_trash(pages.root, FULL).await), forbidden);

    // Hidden, in the other workspace, and nowhere. The caller may edit the second there.
    let unknown = message(tx.live_page(PageId::generate(), VIEW).await);
    assert_eq!(unknown, "no such page");
    for page in [
        pages.diary,
        pages.restricted,
        elsewhere.root,
        elsewhere.trashed,
    ] {
        assert_eq!(message(tx.live_page(page, VIEW).await), unknown);
        assert_eq!(message(tx.page_in_trash(page, VIEW).await), unknown);
        assert_eq!(message(tx.container(on_page(page), VIEW).await), unknown);
    }
    let unknown = message(tx.space(SpaceId::generate(), VIEW).await);
    assert_eq!(unknown, "no such space");
    for space in [pages.closed, pages.private, elsewhere.team] {
        assert_eq!(message(tx.space(space.id, VIEW).await), unknown);
        assert_eq!(message(tx.container(space.top(), VIEW).await), unknown);
    }
    drop(tx);
    test_db.close().await
}

#[tokio::test]
async fn a_space_and_a_container_are_found_with_their_lists() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let mut tx = db
        .write_in(&scope(&db, &world.a.member, world.a.id).await?)
        .await?;
    let team = tx.space(pages.team.id, EDIT).await?;
    assert_eq!(
        (team.space_id(), team.kind()),
        (pages.team.id, SpaceKind::Team)
    );
    assert_eq!(
        (team.access_list_id(), team.level()),
        (pages.team.list, EDIT)
    );
    let private = tx.space(pages.private.id, FULL).await?;
    let owner = Some(world.a.member.id);
    assert_eq!(private.kind(), SpaceKind::Private { owner });

    for (parent, space, parent_id, list, level) in [
        (pages.team.top(), pages.team.id, None, pages.team.list, EDIT),
        (
            on_page(pages.root),
            pages.team.id,
            Some(pages.root),
            pages.team.list,
            EDIT,
        ),
        (
            on_page(pages.restricted),
            pages.team.id,
            Some(pages.restricted),
            pages.restricted_list,
            FULL,
        ),
        (
            on_page(pages.shared),
            pages.closed.id,
            Some(pages.shared),
            pages.shared_list,
            EDIT,
        ),
    ] {
        let container = tx.container(parent, EDIT).await?;
        assert_eq!(
            (container.space_id(), container.parent_id()),
            (space, parent_id)
        );
        assert_eq!(
            (list_in(&mut tx, &container).await?, container.level()),
            (list, level)
        );
    }
    let trashed = tx.container(on_page(pages.trashed), EDIT).await;
    assert_eq!(refused(trashed), Some(ApiErrorCode::PageTrashed));
    drop(tx);
    test_db.close().await
}

/// To put a page in a place, and to see what list it gets.
async fn insert(tx: &mut WorkspaceTx, place: &Container) -> Result<PageId> {
    let (page, list) = (PageId::generate(), list_in(tx, place).await?);
    sqlx::query(
        "INSERT INTO pages (workspace_id, id, space_id, parent_id, position, access_list_id)
         VALUES ($1, $2, $3, $4, 'a9', $5)",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(page.0)
    .bind(place.space_id().0)
    .bind(place.parent_id().map(|parent| parent.0))
    .bind(list.0)
    .execute(tx.conn())
    .await?;
    Ok(page)
}

/// What the place was when it was found does not count, but what it is when a page is put there.
#[tokio::test]
async fn a_page_put_below_one_that_was_restricted_meanwhile_is_restricted() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let mut tx = db.write_in(&owner).await?;
    let place = tx.container(on_page(pages.root), FULL).await?;
    let mut root = tx.live_page(pages.root, FULL).await?;
    relabel(&mut tx, &mut root, SharingMode::Restricted).await?;
    let page = insert(&mut tx, &place).await?;
    tx.commit().await?;

    let member = scope(&db, &world.a.member, world.a.id).await?;
    let read = db.page_access(&member, page, VIEW).await;
    assert_eq!(message(read), "no such page");
    test_db.close().await
}

/// A place that is no place any more: its page went to the trash, or to another space.
#[tokio::test]
async fn nothing_is_put_where_there_is_no_place_any_more() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    for change in [
        "UPDATE pages SET trashed_at = now(), trash_root_id = id WHERE id = $1",
        "UPDATE pages p SET space_id = s.id FROM spaces s WHERE p.id = $1 AND s.name = 'Garden'",
    ] {
        let mut tx = db.write_in(&owner).await?;
        let place = tx.container(on_page(pages.root), FULL).await?;
        let done = sqlx::query(change).bind(pages.root.0).execute(tx.conn());
        assert_eq!(done.await?.rows_affected(), 1);
        let list = list_in(&mut tx, &place).await;
        assert!(matches!(list, Err(DbError::Internal(_))), "{list:?}");
    }
    test_db.close().await
}

/// The member may edit a page in the space `closed`, which is not to know its name.
#[tokio::test]
async fn a_page_in_a_space_does_not_open_the_space() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let mut tx = db.write_in(&member).await?;
    tx.live_page(pages.shared, EDIT).await?;
    let space = tx.space(pages.closed.id, VIEW).await;
    assert_eq!(message(space), "no such space");
    let top = tx.container(pages.closed.top(), VIEW).await;
    assert_eq!(message(top), "no such space");
    drop(tx);
    test_db.close().await
}

/// `Is::<T>::CLONE` is this constant where its bound holds, and else the one of [`Otherwise`].
struct Is<T>(std::marker::PhantomData<T>);

impl<T: Clone> Is<T> {
    const CLONE: bool = true;
}

trait Otherwise {
    const CLONE: bool = false;
}

impl<T> Otherwise for Is<T> {}

/// A copy could be kept, and used after the original has changed.
#[test]
fn what_was_read_under_the_lock_cannot_be_copied() {
    let locked = [
        Is::<LivePage>::CLONE,
        Is::<PageInTrash>::CLONE,
        Is::<LockedSpace>::CLONE,
        Is::<Container>::CLONE,
    ];
    // And one that is, or the others prove nothing.
    assert_eq!((locked, Is::<PageList>::CLONE), ([false; 4], true));
}

#[tokio::test]
async fn what_was_read_belongs_to_its_transaction() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let mut first = db.write_in(&owner).await?;
    let page = first.live_page(pages.root, VIEW).await?;
    let trashed = first.page_in_trash(pages.trashed, VIEW).await?;
    let space = first.space(pages.team.id, VIEW).await?;
    let container = first.container(pages.team.top(), VIEW).await?;
    page.belongs_to(&first)?;
    trashed.belongs_to(&first)?;
    space.belongs_to(&first)?;
    container.belongs_to(&first)?;
    first.commit().await?;

    let second = db.write_in(&owner).await?;
    for result in [
        page.belongs_to(&second),
        trashed.belongs_to(&second),
        space.belongs_to(&second),
        container.belongs_to(&second),
    ] {
        assert!(matches!(result, Err(DbError::Internal(_))), "{result:?}");
    }
    drop(second);
    test_db.close().await
}

/// A second server, so that nothing but the row in Postgres makes one wait for the other.
fn another(test_db: &zettel_test_support::TestDb) -> Db {
    Db::from_pool(test_db.pool().clone())
}

/// Asks for `page` while `change` is being made by somebody who holds the lock.
async fn asked_during(change: &'static str, id: fn(&PageWorld, &Actor) -> Uuid) -> Result<String> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;

    let mut first = another(&test_db).write_in(&owner).await?;
    let mut second = JoinSet::new();
    second.spawn({
        let page = pages.shared;
        async move { message(async { db.write_in(&member).await?.live_page(page, EDIT).await }.await) }
    });
    tokio::time::sleep(A_MOMENT).await;
    assert!(second.try_join_next().is_none(), "it did not wait");
    let id = id(&pages, &world.a.member);
    let done = sqlx::query(change).bind(id).execute(first.conn()).await?;
    assert_eq!(done.rows_affected(), 1);
    first.commit().await?;
    let answer = second.join_next().await.context("no task")??;
    test_db.close().await?;
    Ok(answer)
}

#[tokio::test]
async fn a_page_that_is_trashed_while_someone_waits_for_the_lock_is_in_the_trash() -> Result<()> {
    let answer = asked_during(
        "UPDATE pages SET trashed_at = now(), trash_root_id = id WHERE id = $1",
        |pages, _| pages.shared.0,
    );
    assert_eq!(answer.await?, "this page is in the trash");
    Ok(())
}

#[tokio::test]
async fn access_that_ends_while_someone_waits_for_the_lock_has_ended() -> Result<()> {
    let revoked = asked_during(
        "DELETE FROM access_grants WHERE access_list_id = $1",
        |pages, _| pages.shared_list.0,
    );
    assert_eq!(revoked.await?, "no such page");
    let lowered = asked_during(
        "UPDATE access_grants SET level = 10 WHERE access_list_id = $1",
        |pages, _| pages.shared_list.0,
    );
    assert_eq!(lowered.await?, "your access does not allow this");
    let removed = asked_during("DELETE FROM memberships WHERE user_id = $1", |_, member| {
        member.id.0
    });
    assert_eq!(removed.await?, "no such workspace");
    Ok(())
}

/// Were it not for the lock, the page would be made with the list that everyone can read.
#[tokio::test]
async fn a_page_made_while_its_parent_is_restricted_is_restricted_too() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;

    let mut first = another(&test_db).write_in(&owner).await?;
    let mut root = first.live_page(pages.root, FULL).await?;
    let mut second = JoinSet::new();
    second.spawn({
        let parent = on_page(pages.root);
        async move {
            let mut tx = db.write_in(&member).await?;
            let place = tx.container(parent, EDIT).await?;
            let page = insert(&mut tx, &place).await?;
            tx.commit().await?;
            anyhow::Ok(page)
        }
    });
    tokio::time::sleep(A_MOMENT).await;
    assert!(second.try_join_next().is_none(), "it did not wait");
    relabel(&mut first, &mut root, SharingMode::Restricted).await?;
    let own = root.list().effective();
    sqlx::query(
        "INSERT INTO access_grants (workspace_id, access_list_id, user_id, level)
         VALUES ($1, $2, $3, 30)",
    )
    .bind(world.a.id.0)
    .bind(own.0)
    .bind(world.a.member.id.0)
    .execute(first.conn())
    .await?;
    first.commit().await?;

    let page = second.join_next().await.context("no task")???;
    let list: Uuid = sqlx::query_scalar("SELECT access_list_id FROM pages WHERE id = $1")
        .bind(page.0)
        .fetch_one(test_db.pool())
        .await?;
    assert_eq!(list, own.0);
    test_db.close().await
}

/// The level that was read is the one of `access_list_id`, so if that is wrong nobody gets in.
#[tokio::test]
async fn a_page_that_does_not_use_its_own_list_opens_for_nobody() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let wrong = "UPDATE pages p SET access_list_id = l.id FROM access_lists l
                  WHERE p.id = $1 AND l.space_id = p.space_id AND l.page_id IS NULL";
    // Postgres would not let it happen.
    sqlx::query("ALTER TABLE pages DISABLE TRIGGER USER")
        .execute(test_db.pool())
        .await?;
    run(test_db.pool(), wrong, pages.restricted.0).await?;
    let read = db.page_access(&owner, pages.restricted, VIEW).await;
    assert!(matches!(read, Err(DbError::Internal(_))), "{read:?}");
    let mut tx = db.write_in(&owner).await?;
    let write = tx.live_page(pages.restricted, VIEW).await;
    assert!(matches!(write, Err(DbError::Internal(_))), "{write:?}");
    drop(tx);
    test_db.close().await
}

#[tokio::test]
async fn nobody_but_its_owner_finds_a_private_space() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let tree = Tree::new(&test_db, &world.a);
    let private = tree.private_space(&world.a.member).await?;
    for actor in [&world.a.owner, &world.a.admin, &world.a.guest] {
        let mut tx = db.write_in(&scope(&db, actor, world.a.id).await?).await?;
        assert_eq!(message(tx.space(private.id, VIEW).await), "no such space");
    }
    let everyone = Grantee::Everyone;
    tree.grant(private.list, everyone, VIEW).await?;
    let mut tx = db
        .write_in(&scope(&db, &world.a.owner, world.a.id).await?)
        .await?;
    assert_eq!(tx.space(private.id, VIEW).await?.level(), VIEW);
    drop(tx);
    test_db.close().await
}
