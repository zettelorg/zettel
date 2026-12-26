//! Invites to a single page. They belong to whoever has full access to it, and not to the admins.

use anyhow::Result;
use zettel_api::{ApiErrorCode, UserId, WorkspaceRole};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::PageWorld;

use super::invites::link;
use super::{code, log, tenant_rows};
use crate::support::{scope, world};

async fn open_invites(db: &TestDb, creator: UserId) -> Result<usize> {
    let open = "SELECT id::text FROM invites WHERE created_by = $1::uuid AND accepted_at IS NULL";
    Ok(db.texts(open, &[&creator.0.to_string()]).await?.len())
}

#[tokio::test]
async fn an_admin_finds_no_invite_to_a_page_among_those_to_the_workspace() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let before = tenant_rows(&test_db, world.a.id).await?;
    for actor in [&world.a.admin, &world.a.owner] {
        let admin = scope(&db, actor, world.a.id).await?;
        let listed = db.invites(&admin).await?;
        let ids: Vec<_> = listed.iter().map(|invite| invite.id).collect();
        assert_eq!(ids, [world.a.invite]);
        let renewed = db
            .renew_invite_link(&admin, pages.page_invite, &link(1))
            .await;
        assert_eq!(code(renewed), Some(ApiErrorCode::NotFound));
        let revoked = db.revoke_invite(&admin, pages.page_invite).await;
        assert_eq!(code(revoked), Some(ApiErrorCode::NotFound));
    }
    assert_eq!(tenant_rows(&test_db, world.a.id).await?, before);
    assert!(log(&test_db, world.a.id).await?.is_empty());
    test_db.close().await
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
            _ => db.remove_group_member(&owner, family, member).await?,
        }
        assert_eq!(open_invites(&test_db, member).await?, 0, "{end}");
        test_db.close().await?;
    }
    Ok(())
}
