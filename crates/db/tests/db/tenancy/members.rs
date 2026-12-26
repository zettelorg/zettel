//! Roles, and removing people. What two people do at once is in `member_races.rs`.

use anyhow::Result;
use zettel_api::{ApiErrorCode, ApiTokenId, MemberAccount, TokenScope, UserId, WorkspaceRole};
use zettel_db::{Committed, Readers, WorkspaceSignal};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::Actor;

use super::{DISABLE, announced, code, log, people_changed, token_scope};
use crate::support::{run, scope, world};

const LEAVE: &str = "DELETE FROM memberships WHERE user_id = $1";

/// What `actor` has in workspaces that ends with their membership or their role: API tokens, places
/// in groups, and open invites.
async fn belongings(db: &TestDb, actor: &Actor) -> Result<(i64, i64, i64)> {
    Ok(sqlx::query_as(
        "SELECT (SELECT count(*) FROM api_tokens WHERE user_id = $1),
                (SELECT count(*) FROM group_members WHERE user_id = $1),
                (SELECT count(*) FROM invites WHERE created_by = $1 AND accepted_at IS NULL)",
    )
    .bind(actor.id.0)
    .fetch_one(db.pool())
    .await?)
}

/// Gives `actor` one of each, and an invite that was accepted, which stays.
async fn give_belongings(
    test_db: &TestDb,
    world: &zettel_test_support::fixtures::World,
    actor: &Actor,
) -> Result<()> {
    world.a.api_token(test_db, actor, TokenScope::Read).await?;
    for sql in [
        "INSERT INTO group_members (workspace_id, group_id, user_id)
         SELECT m.workspace_id, g.id, m.user_id FROM memberships m JOIN groups g USING (workspace_id)
          WHERE m.user_id = $1",
        "INSERT INTO invites (workspace_id, id, token_sha256, role, created_by, expires_at, accepted_at)
         SELECT workspace_id, uuidv7(), sha256(uuidv7()::text::bytea), 'member', user_id,
                now() + interval '1 day', now()
           FROM memberships WHERE user_id = $1",
    ] {
        run(test_db.pool(), sql, actor).await?;
    }
    Ok(())
}

#[tokio::test]
async fn members_are_listed_by_name_but_not_to_guests() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let listed = db.members(&member).await?;
    let names: Vec<_> = listed
        .iter()
        .map(|member| (member.display_name.as_str(), member.role))
        .collect();
    assert_eq!(
        names,
        [
            ("admin-a", WorkspaceRole::Admin),
            ("Both", WorkspaceRole::Owner),
            ("guest-a", WorkspaceRole::Guest),
            ("member-a", WorkspaceRole::Member),
            ("owner-a", WorkspaceRole::Owner),
        ]
    );
    assert_eq!(listed[0].email.as_str(), world.a.admin.email);
    let guest = scope(&db, &world.a.guest, world.a.id).await?;
    let refused = db.members(&guest).await;
    assert_eq!(code(refused), Some(ApiErrorCode::Forbidden));
    test_db.close().await
}

/// An admin has to see that no owner can sign in, to know that they may appoint one.
#[tokio::test]
async fn only_admins_see_whose_account_is_disabled() -> Result<()> {
    let (test_db, world, db) = world().await?;
    for owner in [&world.a.owner, &world.both] {
        run(test_db.pool(), DISABLE, owner).await?;
    }
    let (enabled, disabled) = (Some(MemberAccount::Enabled), Some(MemberAccount::Disabled));
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let program = |scope| token_scope(&test_db, &db, &world.a, &world.a.admin, scope);
    for who in [admin.clone(), program(TokenScope::Admin).await?] {
        let seen = db.members(&who).await?;
        // By name: admin-a, Both, guest-a, member-a, owner-a.
        let seen: Vec<_> = seen.iter().map(|member| member.account).collect();
        assert_eq!(seen, [enabled, disabled, enabled, enabled, disabled]);
    }
    let member = scope(&db, &world.a.member, world.a.id).await?;
    for who in [member, program(TokenScope::Read).await?] {
        let seen = db.members(&who).await?;
        assert_eq!(seen.len(), 5);
        assert!(seen.iter().all(|member| member.account.is_none()));
    }

    let owner = WorkspaceRole::Owner;
    let appointed = db.change_role(&admin, world.a.member.id, owner).await?;
    assert_eq!((appointed.role, appointed.account), (owner, enabled));
    test_db.close().await
}

#[tokio::test]
async fn a_new_role_is_logged_and_announced_and_the_same_role_is_no_change() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let mut signals = db.signals();
    let role = WorkspaceRole::Guest;
    let changed = db.change_role(&admin, world.a.member.id, role).await?;
    assert_eq!((changed.user_id, changed.role), (world.a.member.id, role));
    let again = db.change_role(&admin, world.a.member.id, role).await?;
    assert_eq!(again, changed);
    assert_eq!(
        announced(&mut signals),
        [people_changed(world.a.id, world.a.member.id)]
    );
    let lines = log(&test_db, world.a.id).await?;
    assert_eq!(lines, ["member_role_changed member → guest"]);
    let now = scope(&db, &world.a.member, world.a.id).await?;
    assert_eq!(now.shown_role(), role);
    test_db.close().await
}

#[tokio::test]
async fn an_admin_cannot_touch_an_owner() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let mut signals = db.signals();
    let (owner, member) = (world.a.owner.id, world.a.member.id);
    let forbidden = Some(ApiErrorCode::Forbidden);
    for role in WorkspaceRole::ALL {
        let refused = db.change_role(&admin, owner, *role).await;
        assert_eq!(code(refused), forbidden, "{role:?}");
    }
    assert_eq!(code(db.remove_member(&admin, owner).await), forbidden);
    let appointed = db.change_role(&admin, member, WorkspaceRole::Owner).await;
    assert_eq!(code(appointed), forbidden);
    assert!(log(&test_db, world.a.id).await?.is_empty());
    assert!(announced(&mut signals).is_empty());
    test_db.close().await
}

/// The other owner is gone, and then there but disabled, which is the same.
#[tokio::test]
async fn the_last_owner_can_neither_leave_nor_be_demoted() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let last = Some(ApiErrorCode::LastOwner);
    run(test_db.pool(), DISABLE, &world.both).await?;
    for step in ["a disabled owner does not count", "no other owner"] {
        for role in [WorkspaceRole::Admin, WorkspaceRole::Guest] {
            let demoted = db.change_role(&owner, world.a.owner.id, role).await;
            assert_eq!(code(demoted), last, "{step}");
        }
        let left = db.remove_member(&owner, world.a.owner.id).await;
        assert_eq!(code(left), last, "{step}");
        // The second time there is nothing left to delete.
        sqlx::query("DELETE FROM memberships WHERE user_id = $1 AND workspace_id = $2")
            .bind(world.both.id.0)
            .bind(world.a.id.0)
            .execute(test_db.pool())
            .await?;
    }
    assert!(log(&test_db, world.a.id).await?.is_empty());
    test_db.close().await
}

#[tokio::test]
async fn an_owner_can_demote_and_remove_a_disabled_owner() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    run(test_db.pool(), DISABLE, &world.both).await?;
    let admin = WorkspaceRole::Admin;
    db.change_role(&owner, world.both.id, admin).await?;
    db.change_role(&owner, world.both.id, WorkspaceRole::Owner)
        .await?;
    db.remove_member(&owner, world.both.id).await?;
    assert_eq!(
        log(&test_db, world.a.id).await?,
        [
            "member_role_changed owner → admin",
            "member_role_changed admin → owner",
            "member_removed"
        ]
    );
    test_db.close().await
}

#[tokio::test]
async fn an_admin_recovers_a_workspace_without_an_enabled_owner() -> Result<()> {
    let (test_db, world, db) = world().await?;
    for owner in [&world.a.owner, &world.both] {
        run(test_db.pool(), DISABLE, owner).await?;
    }
    let (owner, member) = (WorkspaceRole::Owner, world.a.member.id);
    let forbidden = Some(ApiErrorCode::Forbidden);
    let program = token_scope(&test_db, &db, &world.a, &world.a.admin, TokenScope::Admin).await?;
    let refused = db.change_role(&program, member, owner).await;
    assert_eq!(code(refused), forbidden, "it takes a person at a browser");
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let refused = db.remove_member(&admin, world.a.owner.id).await;
    assert_eq!(code(refused), forbidden, "a disabled owner is an owner");

    let recovered = db.change_role(&admin, member, owner).await?;
    assert_eq!(recovered.role, owner);
    assert_eq!(log(&test_db, world.a.id).await?, ["owner_recovered"]);
    // From now on there is an owner again.
    let second = db.change_role(&admin, world.a.guest.id, owner).await;
    assert_eq!(code(second), forbidden);
    test_db.close().await
}

#[tokio::test]
async fn a_token_of_an_owner_does_not_decide_about_owners() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let program = token_scope(&test_db, &db, &world.a, &world.a.owner, TokenScope::Admin).await?;
    let forbidden = Some(ApiErrorCode::Forbidden);
    let (owner, admin) = (WorkspaceRole::Owner, WorkspaceRole::Admin);
    for (user, role) in [
        (world.a.member.id, owner),
        (world.both.id, admin),
        (world.a.owner.id, admin),
    ] {
        let refused = db.change_role(&program, user, role).await;
        assert_eq!(code(refused), forbidden, "{role:?}");
    }
    let removed = db.remove_member(&program, world.both.id).await;
    assert_eq!(code(removed), forbidden);
    // What admins do is what it is for.
    db.change_role(&program, world.a.member.id, admin).await?;
    test_db.close().await
}

#[tokio::test]
async fn leaving_ends_everything_that_came_with_the_membership() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let admin = &world.a.admin;
    give_belongings(&test_db, &world, admin).await?;
    assert_eq!(belongings(&test_db, admin).await?, (1, 1, 1));
    // One of somebody else, which stays.
    world
        .a
        .api_token(&test_db, &world.a.owner, TokenScope::Read)
        .await?;
    let token: uuid::Uuid = sqlx::query_scalar("SELECT id FROM api_tokens WHERE user_id = $1")
        .bind(admin.id.0)
        .fetch_one(test_db.pool())
        .await?;
    let mut signals = db.signals();
    let own = scope(&db, admin, world.a.id).await?;
    db.remove_member(&own, admin.id).await?;
    assert_eq!(belongings(&test_db, admin).await?, (0, 0, 0));
    assert_eq!(belongings(&test_db, &world.a.owner).await?, (1, 0, 0));
    let told = Committed::Workspace {
        id: world.a.id,
        signals: vec![
            WorkspaceSignal::TokenEnded(ApiTokenId(token)),
            WorkspaceSignal::MembersChanged,
            WorkspaceSignal::AccessChanged(Readers::People(vec![admin.id])),
        ],
    };
    assert_eq!(announced(&mut signals), [told]);
    assert_eq!(log(&test_db, world.a.id).await?, ["member_left"]);
    let entered = scope(&db, admin, world.a.id).await;
    assert!(entered.is_err(), "still a member");
    let accepted: i64 = sqlx::query_scalar("SELECT count(*) FROM invites WHERE created_by = $1")
        .bind(admin.id.0)
        .fetch_one(test_db.pool())
        .await?;
    assert_eq!(accepted, 1, "an accepted invite is history");
    let again = db.remove_member(&own, admin.id).await;
    assert_eq!(code(again), Some(ApiErrorCode::NotFound));
    test_db.close().await
}

#[tokio::test]
async fn being_removed_ends_the_same_things() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let admin = &world.a.admin;
    give_belongings(&test_db, &world, admin).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    db.remove_member(&owner, admin.id).await?;
    assert_eq!(belongings(&test_db, admin).await?, (0, 0, 0));
    assert_eq!(log(&test_db, world.a.id).await?, ["member_removed"]);
    // Only in this workspace.
    assert_eq!(belongings(&test_db, &world.b.admin).await?, (0, 0, 1));
    test_db.close().await
}

#[tokio::test]
async fn only_falling_below_admin_ends_open_invites() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let admin = &world.a.admin;
    run(
        test_db.pool(),
        "UPDATE memberships SET role = 'owner' WHERE user_id = $1",
        admin,
    )
    .await?;
    let role = WorkspaceRole::Admin;
    db.change_role(&owner, admin.id, role).await?;
    assert_eq!(belongings(&test_db, admin).await?, (0, 0, 1));
    db.change_role(&owner, admin.id, WorkspaceRole::Member)
        .await?;
    assert_eq!(belongings(&test_db, admin).await?, (0, 0, 0));
    db.change_role(&owner, admin.id, role).await?;
    assert_eq!(belongings(&test_db, admin).await?, (0, 0, 0));
    test_db.close().await
}

/// Below admin, the answer does not depend on whether there is such a member.
#[tokio::test]
async fn a_stranger_is_not_found_and_only_admins_learn_that() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let guest = scope(&db, &world.a.guest, world.a.id).await?;
    let role = WorkspaceRole::Member;
    for stranger in [UserId::generate(), world.b.member.id, world.outsider.id] {
        let changed = db.change_role(&admin, stranger, role).await;
        assert_eq!(code(changed), Some(ApiErrorCode::NotFound));
        let removed = db.remove_member(&admin, stranger).await;
        assert_eq!(code(removed), Some(ApiErrorCode::NotFound));
        let asked = db.remove_member(&guest, stranger).await;
        assert_eq!(code(asked), Some(ApiErrorCode::Forbidden));
        let asked = db.change_role(&guest, stranger, role).await;
        assert_eq!(code(asked), Some(ApiErrorCode::Forbidden));
    }
    for (who, target) in [
        (&world.a.member, world.a.guest.id),
        (&world.a.guest, world.a.member.id),
    ] {
        let who = scope(&db, who, world.a.id).await?;
        let removed = db.remove_member(&who, target).await;
        assert_eq!(code(removed), Some(ApiErrorCode::Forbidden));
        let changed = db.change_role(&who, target, role).await;
        assert_eq!(code(changed), Some(ApiErrorCode::Forbidden));
    }
    let rows = sqlx::query(LEAVE)
        .bind(world.b.member.id.0)
        .execute(test_db.pool());
    assert_eq!(rows.await?.rows_affected(), 1, "B kept its member");
    test_db.close().await
}

#[tokio::test]
async fn everybody_is_shown_by_their_name_guests_and_programs_too() -> Result<()> {
    let (test_db, world, db) = world().await?;
    for actor in [&world.a.owner, &world.a.guest] {
        let scope = scope(&db, actor, world.a.id).await?;
        let caller = db.caller(&scope).await?;
        let name = "SELECT display_name FROM users WHERE id = $1::uuid";
        let name = test_db.texts(name, &[&actor.id.0.to_string()]).await?;
        assert_eq!(caller.user_id, actor.id);
        assert_eq!(Some(caller.display_name.as_str()), name[0].as_deref());
    }
    test_db.close().await
}
