//! Invites to a single page. They belong to whoever has full access to it, and not to the admins.

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::{
    AccessLevel, ApiErrorCode, GuestLevel, Invite, InviteGrant, InviteId, InviteLabel,
    InviteLifetime, InviteRole, InviteStatus, NewGuestInvite, NewPassword, PageId, ParentRef,
    ResetToken, UserId, WorkspaceRole,
};
use zettel_db::{Committed, Db, Invitee, PasswordHash, Scope, SecretHash, WorkspaceSignal};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, PageWorld, Tree};

use super::invites::{link, made};
use super::{DISABLE, ENABLE, announced, code, log, tenant_rows, until_waiting};
use crate::access::{person, remove, sees, set, touches};
use crate::support::{handle, run, scope, session, world};

const INVALID: Option<ApiErrorCode> = Some(ApiErrorCode::LinkInvalid);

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

fn guest_invite(level: GuestLevel) -> Result<NewGuestInvite> {
    Ok(NewGuestInvite {
        level,
        label: InviteLabel::try_from("Gus".to_owned())?,
        lifetime: InviteLifetime::Week,
    })
}

async fn page_invites(db: &Db, reader: &Scope, page: PageId) -> Result<Vec<Invite>> {
    let access = db.page_access(reader, page, AccessLevel::View).await?;
    Ok(db.page_invites(&access).await?)
}

/// Accepts the link number `n` as somebody who is signed in.
async fn accept(db: &Db, actor: &Actor, n: u8) -> Result<Option<ApiErrorCode>> {
    let current = session(db, actor).await?.context("signed in")?;
    Ok(code(
        db.accept_invite(&link(n), Invitee::Current(&current)).await,
    ))
}

/// Neither an owner of the workspace nor an admin has to agree.
#[tokio::test]
async fn whoever_has_full_access_to_a_page_invites_guests_to_it() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let (page_id, level) = (pages.restricted, GuestLevel::Comment);
    let new = guest_invite(level)?;
    let made = db
        .create_page_invite(&member, page_id, &new, &link(1))
        .await?;
    assert_eq!(made.grant, InviteGrant::Page { page_id, level });
    assert_eq!(
        (&made.label, &made.status),
        (&new.label, &InviteStatus::Pending)
    );
    let listed = page_invites(&db, &member, page_id).await?;
    assert_eq!(listed.len(), 2);
    assert_eq!((&listed[0], listed[1].id), (&made, pages.page_invite));
    // Nothing in it says to which page.
    assert_eq!(log(&test_db, world.a.id).await?, ["invite_created guest"]);

    let shown = db.preview_invite(&link(1), None).await?;
    assert_eq!(
        (shown.role, shown.expires_at),
        (InviteRole::Guest, made.expires_at)
    );
    let renewed = db
        .renew_page_invite_link(&member, page_id, made.id, &link(2))
        .await?;
    assert_eq!(renewed, made.expires_at);
    assert_eq!(code(db.preview_invite(&link(1), None).await), INVALID);
    db.preview_invite(&link(2), None).await?;
    db.revoke_page_invite(&member, page_id, made.id).await?;
    assert_eq!(code(db.preview_invite(&link(2), None).await), INVALID);
    assert_eq!(page_invites(&db, &member, page_id).await?.len(), 1);
    let log = log(&test_db, world.a.id).await?;
    assert_eq!(
        log,
        [
            "invite_created guest",
            "invite_link_renewed",
            "invite_revoked"
        ]
    );
    test_db.close().await
}

#[tokio::test]
async fn inviting_to_a_page_takes_full_access_to_it() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let b = PageWorld::create(&test_db, &world.b).await?;
    let tree = Tree::new(&test_db, &world.a);
    let (to_root, _) = tree
        .invite(pages.root, AccessLevel::View, &world.a.owner)
        .await?;
    let new = guest_invite(GuestLevel::View)?;
    let before = tenant_rows(&test_db, world.a.id).await?;
    let (not_found, forbidden) = (Some(ApiErrorCode::NotFound), Some(ApiErrorCode::Forbidden));
    for (actor, page, invite, expected) in [
        (
            &world.a.owner,
            pages.restricted,
            pages.page_invite,
            not_found,
        ),
        (
            &world.a.admin,
            pages.restricted,
            pages.page_invite,
            not_found,
        ),
        (&world.a.owner, b.restricted, b.page_invite, not_found),
        (&world.a.owner, PageId::generate(), to_root, not_found),
        (&world.a.member, pages.root, to_root, forbidden),
        (&world.a.guest, pages.extended, to_root, forbidden),
    ] {
        let by = scope(&db, actor, world.a.id).await?;
        let refused = [
            code(db.create_page_invite(&by, page, &new, &link(1)).await),
            code(db.renew_page_invite_link(&by, page, invite, &link(2)).await),
            code(db.revoke_page_invite(&by, page, invite).await),
        ];
        assert_eq!(refused, [expected; 3], "{} {page:?}", actor.email);
        if expected == forbidden {
            let access = db.page_access(&by, page, AccessLevel::View).await?;
            assert_eq!(code(db.page_invites(&access).await), forbidden);
        }
    }
    // Full access to the page, but the invite is to another one, to the workspace, of B, or none.
    let member = scope(&db, &world.a.member, world.a.id).await?;
    for invite in [to_root, world.a.invite, b.page_invite, InviteId::generate()] {
        let renewed = db
            .renew_page_invite_link(&member, pages.restricted, invite, &link(1))
            .await;
        assert_eq!(code(renewed), not_found);
        let revoked = db
            .revoke_page_invite(&member, pages.restricted, invite)
            .await;
        assert_eq!(code(revoked), not_found);
    }
    assert_eq!(tenant_rows(&test_db, world.a.id).await?, before);
    test_db.close().await
}

/// What they can open, list and learn.
#[tokio::test]
async fn an_invited_guest_sees_the_page_and_what_goes_with_it_and_nothing_else() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let tree = Tree::new(&test_db, &world.a);
    let below = ParentRef::Page {
        page_id: pages.restricted,
    };
    tree.page(below, "Item").await?;
    let closed = tree.page(below, "Bonus").await?;
    tree.restrict(closed).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let new = guest_invite(GuestLevel::Comment)?;
    db.create_page_invite(&member, pages.restricted, &new, &link(1))
        .await?;

    let before = sees(&test_db, &db, &member).await?;
    let mut signals = db.signals();
    let current = session(&db, &world.outsider).await?.context("signed in")?;
    let joined = db
        .accept_invite(&link(1), Invitee::Current(&current))
        .await?;
    assert_eq!((joined.id, joined.role), (world.a.id, WorkspaceRole::Guest));
    let told = Committed::Workspace {
        id: world.a.id,
        signals: vec![
            WorkspaceSignal::MembersChanged,
            touches(&[&world.outsider]),
            touches(&[&world.outsider]),
        ],
    };
    assert_eq!(announced(&mut signals), [told]);
    let gus = scope(&db, &world.outsider, world.a.id).await?;
    assert_eq!(
        sees(&test_db, &db, &gus).await?,
        ["Item comment", "Salaries comment"]
    );
    assert_eq!(db.spaces(&gus).await?, []);
    let forbidden = Some(ApiErrorCode::Forbidden);
    assert_eq!(code(db.members(&gus).await), forbidden);
    assert_eq!(code(db.groups(&gus).await), forbidden);
    assert_eq!(code(db.invites(&gus).await), forbidden);
    assert_eq!(code(db.orphans(&gus).await), forbidden);
    assert_eq!(
        sees(&test_db, &db, &member).await?,
        before,
        "nobody else gains or loses"
    );
    let log = log(&test_db, world.a.id).await?;
    assert_eq!(log, ["invite_created guest", "member_joined guest"]);

    let listed = page_invites(&db, &member, pages.restricted).await?;
    let InviteStatus::Accepted { by: Some(by), .. } = &listed[0].status else {
        anyhow::bail!("not accepted: {listed:?}");
    };
    assert_eq!(by.user_id, world.outsider.id);
    // It is used up, and there is nothing to withdraw any more: they are in.
    assert_eq!(accept(&db, &world.b.member, 1).await?, INVALID);
    let revoked = db
        .revoke_page_invite(&member, pages.restricted, listed[0].id)
        .await;
    assert_eq!(code(revoked), Some(ApiErrorCode::Conflict));
    let renewed = db
        .renew_page_invite_link(&member, pages.restricted, listed[0].id, &link(2))
        .await;
    assert_eq!(code(renewed), Some(ApiErrorCode::Conflict));
    db.set_page_grant(&member, pages.restricted, remove(person(&world.outsider)))
        .await?;
    assert_eq!(sees(&test_db, &db, &gus).await?, Vec::<String>::new());
    test_db.close().await
}

/// With the level they have already, more, and less.
#[tokio::test]
async fn a_member_gets_what_an_invite_adds_and_keeps_the_rest() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let a = &world.a;
    let owner = scope(&db, &a.owner, a.id).await?;
    let member = scope(&db, &a.member, a.id).await?;
    let rows = "SELECT concat_ws(' ', access_list_id, user_id, level) FROM access_grants
                UNION ALL SELECT concat_ws(' ', id, inherits_from) FROM access_lists
                UNION ALL SELECT concat_ws(' ', user_id, role) FROM memberships ORDER BY 1";
    let mut n = 0;
    for (page, by, level, actor, was, now) in [
        // The admin may edit through everyone, so no list is made for less than that.
        (
            pages.root,
            &owner,
            GuestLevel::View,
            &a.admin,
            "Plan edit",
            "Plan edit",
        ),
        (
            pages.root,
            &owner,
            GuestLevel::Edit,
            &a.admin,
            "Plan edit",
            "Plan edit",
        ),
        // The one who made it has full access.
        (
            pages.root,
            &owner,
            GuestLevel::Edit,
            &a.owner,
            "Plan full",
            "Plan full",
        ),
        (
            pages.extended,
            &owner,
            GuestLevel::View,
            &a.guest,
            "Notes for Gus comment",
            "Notes for Gus comment",
        ),
        (
            pages.extended,
            &owner,
            GuestLevel::Edit,
            &a.guest,
            "Notes for Gus comment",
            "Notes for Gus edit",
        ),
        (
            pages.restricted,
            &member,
            GuestLevel::View,
            &a.admin,
            "",
            "Salaries view",
        ),
        (
            pages.restricted,
            &member,
            GuestLevel::Edit,
            &a.admin,
            "Salaries view",
            "Salaries edit",
        ),
        (
            pages.restricted,
            &member,
            GuestLevel::Comment,
            &a.admin,
            "Salaries edit",
            "Salaries edit",
        ),
        (
            pages.root,
            &owner,
            GuestLevel::View,
            &a.guest,
            "",
            "Plan view",
        ),
    ] {
        n += 1;
        db.create_page_invite(by, page, &guest_invite(level)?, &link(n))
            .await?;
        let reader = scope(&db, actor, a.id).await?;
        let (before, stored) = (
            sees(&test_db, &db, &reader).await?,
            test_db.texts(rows, &[]).await?,
        );
        let has =
            |seen: &[String], line: &str| line.is_empty() || seen.iter().any(|seen| seen == line);
        assert!(has(&before, was), "{was}: {before:?}");
        assert_eq!(accept(&db, actor, n).await?, None, "{was}");
        let after = sees(&test_db, &db, &reader).await?;
        assert!(has(&after, now), "{now}: {after:?}");
        let again = scope(&db, actor, a.id).await?;
        assert_eq!(again.shown_role(), reader.shown_role());
        if was == now {
            assert_eq!(after, before);
            assert_eq!(
                test_db.texts(rows, &[]).await?,
                stored,
                "{was}: something was stored"
            );
        }
        assert_eq!(
            code(db.preview_invite(&link(n), None).await),
            INVALID,
            "it is used up"
        );
    }
    let joined = log(&test_db, a.id).await?;
    assert!(
        !joined.iter().any(|line| line.starts_with("member_joined")),
        "{joined:?}"
    );
    test_db.close().await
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
        .enter(
            &crate::support::principal(&db, &world.outsider).await?,
            world.a.id,
        )
        .await;
    assert_eq!(code(gus), Some(ApiErrorCode::NotFound));
    test_db.close().await
}

/// Two links for one person who is no member yet, at once: the second one finds a member.
#[tokio::test]
async fn two_invites_at_once_make_one_membership_with_both_pages() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let new = guest_invite(GuestLevel::View)?;
    db.create_page_invite(&owner, pages.root, &new, &link(1))
        .await?;
    db.create_page_invite(&member, pages.restricted, &new, &link(2))
        .await?;
    let other = handle(&test_db);
    let (one, two) = tokio::join!(
        accept(&db, &world.outsider, 1),
        accept(&other, &world.outsider, 2)
    );
    assert_eq!((one?, two?), (None, None));
    let gus = scope(&db, &world.outsider, world.a.id).await?;
    assert_eq!(
        sees(&test_db, &db, &gus).await?,
        [
            "Budget view",
            "Notes for Gus view",
            "Plan view",
            "Salaries view"
        ]
    );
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
    db.reset_password(&hash, &password).await?;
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
