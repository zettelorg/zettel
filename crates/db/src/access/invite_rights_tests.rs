use anyhow::Result;
use sqlx::PgPool;
use zettel_api::{Grantee, InviteId, ParentRef};
use zettel_test_support::fixtures::{PageWorld, Tree, World};

use super::*;
use crate::write::tests::{scope, world};

/// Something that makes the member's invite to `restricted` useless.
struct Change {
    what: &'static str,
    sql: &'static str,
    id: fn(&World, &PageWorld) -> Uuid,
    /// The invite is good again if this is undone, so it is kept.
    is_temporary: bool,
}

const CHANGES: [Change; 6] = [
    Change {
        what: "the creator keeps less than full access",
        sql: "UPDATE access_grants SET level = 30 WHERE access_list_id = $1",
        id: |_, pages| pages.restricted_list.0,
        is_temporary: false,
    },
    Change {
        what: "the creator loses access",
        sql: "DELETE FROM access_grants WHERE access_list_id = $1",
        id: |_, pages| pages.restricted_list.0,
        is_temporary: false,
    },
    Change {
        what: "the creator becomes a guest",
        sql: "UPDATE memberships SET role = 'guest' WHERE user_id = $1",
        id: |world, _| world.a.member.id.0,
        is_temporary: false,
    },
    Change {
        what: "the creator leaves",
        sql: "DELETE FROM memberships WHERE user_id = $1",
        id: |world, _| world.a.member.id.0,
        is_temporary: false,
    },
    Change {
        what: "the creator is disabled",
        sql: "UPDATE users SET disabled_at = now() WHERE id = $1",
        id: |world, _| world.a.member.id.0,
        is_temporary: true,
    },
    Change {
        what: "the page is in the trash",
        sql: "UPDATE pages SET trashed_at = now(), trash_root_id = id WHERE id = $1",
        id: |_, pages| pages.restricted.0,
        is_temporary: true,
    },
];

async fn is_there(pool: &PgPool, invite: InviteId) -> Result<bool> {
    let found = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM invites WHERE id = $1)");
    Ok(found.bind(invite.0).fetch_one(pool).await?)
}

#[tokio::test]
async fn an_invite_lasts_as_long_as_the_right_of_its_creator() -> Result<()> {
    for change in CHANGES {
        let what = change.what;
        let (test_db, world, db) = world().await?;
        let pages = PageWorld::create(&test_db, &world.a).await?;
        let (workspace, creator) = (world.a.id, world.a.member.id);
        let owner = scope(&db, &world.a.owner, workspace).await?;

        let mut tx = db.write_in(&owner).await?;
        assert!(can_be_accepted(tx.conn(), workspace, creator, pages.restricted).await?);
        prune_page_invites(&mut tx).await?;
        tx.commit().await?;
        assert!(
            is_there(test_db.pool(), pages.page_invite).await?,
            "too early"
        );

        let id = (change.id)(&world, &pages);
        let done = sqlx::query(change.sql)
            .bind(id)
            .execute(test_db.pool())
            .await?;
        assert_eq!(done.rows_affected(), 1, "{what}");

        let mut tx = db.write_in(&owner).await?;
        let is_good = can_be_accepted(tx.conn(), workspace, creator, pages.restricted).await?;
        assert!(!is_good, "{what}");
        prune_page_invites(&mut tx).await?;
        tx.commit().await?;
        let stays = is_there(test_db.pool(), pages.page_invite).await?;
        assert_eq!(stays, change.is_temporary, "{what}");
        test_db.close().await?;
    }
    Ok(())
}

#[tokio::test]
async fn full_access_to_another_page_or_in_another_workspace_does_not_count() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = PageWorld::create(&test_db, &world.a).await?;
    let b = PageWorld::create(&test_db, &world.b).await?;
    let member = &world.a.member;
    let mut tx = db
        .write_in(&scope(&db, &world.a.owner, world.a.id).await?)
        .await?;
    // Edit, full in the other workspace alone, and a page that is not in the one asked about.
    let their_own = world.b.member.id;
    for (creator, page) in [
        (member.id, a.root),
        (their_own, a.restricted),
        (their_own, b.restricted),
    ] {
        assert!(!can_be_accepted(tx.conn(), world.a.id, creator, page).await?);
    }
    assert!(can_be_accepted(tx.conn(), world.b.id, their_own, b.restricted).await?);
    drop(tx);
    test_db.close().await
}

#[tokio::test]
async fn pruning_leaves_every_other_invite_alone() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = PageWorld::create(&test_db, &world.a).await?;
    let b = PageWorld::create(&test_db, &world.b).await?;
    let (level, pool) = (AccessLevel::View, test_db.pool());
    let (here, there) = (Tree::new(&test_db, &world.a), Tree::new(&test_db, &world.b));

    // `both` may edit these two pages, which is not enough to invite anybody.
    let (useless, _) = here.invite(a.root, level, &world.both).await?;
    let (elsewhere, _) = there.invite(b.root, level, &world.both).await?;
    let (used, _) = here.invite(a.root, level, &world.both).await?;
    sqlx::query("UPDATE invites SET accepted_at = now() WHERE id = $1")
        .bind(used.0)
        .execute(pool)
        .await?;
    // The same creator, with full access here.
    let page = here
        .page(ParentRef::Page { page_id: a.root }, "Mine")
        .await?;
    let list = here.restrict(page).await?;
    let both = Grantee::User {
        user_id: world.both.id,
    };
    here.grant(list, both, AccessLevel::Full).await?;
    let (good, _) = here.invite(page, level, &world.both).await?;

    let mut tx = db
        .write_in(&scope(&db, &world.a.owner, world.a.id).await?)
        .await?;
    prune_page_invites(&mut tx).await?;
    tx.commit().await?;
    for (invite, stays) in [
        (useless, false),
        (elsewhere, true),
        (used, true),
        (good, true),
        (a.page_invite, true),
        // To the workspace, and not to a page.
        (world.a.invite, true),
    ] {
        assert_eq!(is_there(pool, invite).await?, stays);
    }
    test_db.close().await
}
