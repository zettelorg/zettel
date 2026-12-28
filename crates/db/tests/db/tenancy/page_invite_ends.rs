//! When an invite to a page stops working, and when it does not.

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::{
    AccessLevel, ApiErrorCode, GuestLevel, NewPassword, ResetToken, UserId, WorkspaceRole,
};
use zettel_db::{Invitee, PasswordHash, SecretHash};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{PageWorld, Tree};

use super::invites::{link, made};
use super::page_invites::{INVALID, guest_invite, page_invites};
use super::{DISABLE, ENABLE, code, log, until_waiting};
use crate::access::{person, remove, set};
use crate::support::{principal, run, scope, session, world};

async fn open_invites(db: &TestDb, creator: UserId) -> Result<usize> {
    let open = "SELECT id::text FROM invites WHERE created_by = $1::uuid AND accepted_at IS NULL";
    Ok(db.texts(open, &[&creator.0.to_string()]).await?.len())
}

/// The right to share the page is not the one that they lose.
#[tokio::test]
async fn an_admin_who_becomes_a_member_keeps_their_invites_to_pages() -> Result<()> {
    let (test_db, world, db) = world().await?;
    PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let member = world.a.member.id;
    db.change_role(&owner, member, WorkspaceRole::Admin).await?;
    db.change_role(&owner, member, WorkspaceRole::Member)
        .await?;
    assert_eq!(open_invites(&test_db, member).await?, 1);
    test_db.close().await
}

/// Every way to lose full access to a page that is not a change of the page itself.
#[tokio::test]
async fn an_invite_to_a_page_ends_with_the_right_of_whoever_made_it() -> Result<()> {
    for end in ["guest", "removed", "group member removed", "group deleted"] {
        let (test_db, world, db) = world().await?;
        let pages = PageWorld::create(&test_db, &world.a).await?;
        let (owner, member) = (
            scope(&db, &world.a.owner, world.a.id).await?,
            world.a.member.id,
        );
        let family = world
            .a
            .group_of(&test_db, "Board", &[&world.a.member])
            .await?;
        if end.starts_with("group") {
            // They have full access through the group alone.
            let through_the_group = "UPDATE access_grants SET user_id = NULL, group_id = $1::uuid
                                      WHERE access_list_id = $2::uuid";
            let ids = [family.0.to_string(), pages.restricted_list.0.to_string()];
            test_db.run(through_the_group, &[&ids[0], &ids[1]]).await?;
        }
        db.change_role(&owner, world.both.id, WorkspaceRole::Admin)
            .await?;
        assert_eq!(open_invites(&test_db, member).await?, 1, "{end}: too early");
        match end {
            "guest" => drop(db.change_role(&owner, member, WorkspaceRole::Guest).await?),
            "removed" => db.remove_member(&owner, member).await?,
            "group deleted" => db.delete_group(&owner, family).await?,
            _ => drop(db.remove_group_member(&owner, family, member).await?),
        }
        assert_eq!(open_invites(&test_db, member).await?, 0, "{end}");
        test_db.close().await?;
    }
    Ok(())
}

/// Every reason not to be let in, before and after which the link is as good as it was.
#[tokio::test]
async fn an_invite_works_while_its_maker_has_full_access_to_a_page_that_is_there() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let token = made(&pages.page_invite_token)?;
    let maker = &world.a.member;
    let outsider = session(&db, &world.outsider).await?.context("signed in")?;
    let members = "SELECT user_id::text FROM memberships ORDER BY 1";
    let before = test_db.texts(members, &[]).await?;
    // Directly in the database, so that nothing tidies up.
    for (end, undo) in [
        (DISABLE, ENABLE),
        (
            "UPDATE access_grants g SET level = 30 FROM pages p
              WHERE g.user_id = $1 AND p.access_list_id = g.access_list_id AND p.title = 'Salaries'",
            "UPDATE access_grants g SET level = 40 FROM pages p
              WHERE g.user_id = $1 AND p.access_list_id = g.access_list_id AND p.title = 'Salaries'",
        ),
        (
            "UPDATE memberships SET role = 'guest' WHERE user_id = $1",
            "UPDATE memberships SET role = 'member' WHERE user_id = $1",
        ),
        (
            "UPDATE pages SET trashed_at = now(), trash_root_id = id, trashed_by = $1 WHERE title = 'Salaries'
                AND workspace_id = (SELECT workspace_id FROM memberships WHERE user_id = $1)",
            "UPDATE pages SET trashed_at = NULL, trash_root_id = NULL, trashed_by = NULL
              WHERE title = 'Salaries' AND trashed_by = $1",
        ),
    ] {
        db.preview_invite(&token, None).await?;
        run(test_db.pool(), end, maker).await?;
        let shown = db.preview_invite(&token, None).await;
        let accepted = db.accept_invite(&token, Invitee::Current(&outsider)).await;
        assert_eq!([code(shown), code(accepted)], [INVALID; 2], "{end}");
        assert_eq!(test_db.texts(members, &[]).await?, before);
        run(test_db.pool(), undo, maker).await?;
    }
    db.accept_invite(&token, Invitee::Current(&outsider))
        .await?;
    test_db.close().await
}

/// The maker loses full access while somebody waits for the lock of the workspace with their link.
#[tokio::test]
async fn the_right_of_the_maker_is_asked_for_again_under_the_lock() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let token = made(&pages.page_invite_token)?;
    let mut lock = test_db.pool().begin().await?;
    sqlx::query("SELECT 1 FROM workspaces WHERE id = $1 FOR NO KEY UPDATE")
        .bind(world.a.id.0)
        .execute(&mut *lock)
        .await?;
    let outsider = session(&db, &world.outsider).await?.context("signed in")?;
    let mut accepting = JoinSet::new();
    let accept = db.clone();
    accepting.spawn(async move {
        code(
            accept
                .accept_invite(&token, Invitee::Current(&outsider))
                .await,
        )
    });
    until_waiting(&test_db, 1).await?;
    sqlx::query("UPDATE access_grants SET level = 30 WHERE access_list_id = $1")
        .bind(pages.restricted_list.0)
        .execute(&mut *lock)
        .await?;
    lock.commit().await?;
    assert_eq!(accepting.join_next().await.context("no task")??, INVALID);
    let gus = db
        .enter(&principal(&db, &world.outsider).await?, world.a.id)
        .await;
    assert_eq!(code(gus), Some(ApiErrorCode::NotFound));
    test_db.close().await
}

#[tokio::test]
async fn an_invite_ends_with_the_page_and_with_a_new_password_of_its_maker() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let open = "SELECT id::text FROM invites WHERE page_id IS NOT NULL AND workspace_id = $1::uuid";
    let id = world.a.id.0.to_string();
    let (_, token) = Tree::new(&test_db, &world.a)
        .invite(pages.child, AccessLevel::View, &world.a.owner)
        .await?;
    assert_eq!(test_db.texts(open, &[&id]).await?.len(), 2);
    test_db
        .run(
            "DELETE FROM pages WHERE id = $1::uuid",
            &[&pages.restricted.0.to_string()],
        )
        .await?;
    let gone = db
        .preview_invite(&made(&pages.page_invite_token)?, None)
        .await;
    assert_eq!(code(gone), INVALID);

    db.preview_invite(&made(&token)?, None).await?;
    let whose = "UPDATE password_resets SET user_id = $1::uuid";
    let maker = world.a.owner.id.0.to_string();
    test_db.run(whose, &[&maker]).await?;
    let hash = SecretHash::of(&ResetToken::try_from(world.reset_token.clone())?);
    let password = PasswordHash::of(&NewPassword::try_from("correct horse".to_owned())?);
    db.reset_password(&hash, &password, None).await?;
    let log = log(&test_db, world.a.id).await?;
    assert_eq!(log, ["page_invite_revoked"], "without naming the page");
    assert_eq!(code(db.preview_invite(&made(&token)?, None).await), INVALID);
    assert_eq!(test_db.texts(open, &[&id]).await?, []);
    test_db.close().await
}

/// It cannot be used while the page is there, and can again when the page is back.
#[tokio::test]
async fn an_invite_to_a_page_in_the_trash_can_be_withdrawn_and_not_renewed() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    Tree::new(&test_db, &world.a)
        .trash(pages.restricted)
        .await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let trashed = Some(ApiErrorCode::PageTrashed);
    let new = guest_invite(GuestLevel::View)?;
    let (page, invite) = (pages.restricted, pages.page_invite);
    assert_eq!(
        code(db.create_page_invite(&member, page, &new, &link(1)).await),
        trashed
    );
    assert_eq!(
        code(
            db.renew_page_invite_link(&member, page, invite, &link(1))
                .await
        ),
        trashed
    );
    assert_eq!(page_invites(&db, &member, page).await?.len(), 1);
    db.revoke_page_invite(&member, page, invite).await?;
    assert_eq!(page_invites(&db, &member, page).await?, []);
    test_db.close().await
}

/// Whoever renews it answers for it from then on.
#[tokio::test]
async fn a_renewed_invite_to_a_page_is_the_callers() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let full = set(person(&world.a.admin), AccessLevel::Full);
    db.set_page_grant(&member, pages.restricted, full).await?;
    db.renew_page_invite_link(&admin, pages.restricted, pages.page_invite, &link(1))
        .await?;
    db.set_page_grant(&admin, pages.restricted, remove(person(&world.a.member)))
        .await?;
    db.preview_invite(&link(1), None).await?;
    test_db.close().await
}
