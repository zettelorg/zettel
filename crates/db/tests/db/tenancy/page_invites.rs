//! Invites to a single page. They belong to whoever has full access to it, and not to the admins. When
//! one stops working is in `page_invite_ends.rs`.

use anyhow::{Context as _, Result};
use zettel_api::{
    AccessLevel, ApiErrorCode, GuestLevel, Invite, InviteGrant, InviteId, InviteLabel,
    InviteLifetime, InvitePreviewGrant, InviteStatus, InviteViewer, NewGuestInvite, PageId,
    ParentRef, WorkspaceRole,
};
use zettel_db::{Committed, Db, Invitee, Scope, WorkspaceSignal};
use zettel_test_support::fixtures::{Actor, PageWorld, Tree};

use super::invites::link;
use super::{announced, code, log, tenant_rows};
use crate::access::{person, remove, sees, touches};
use crate::support::{handle, scope, session, world};

pub(super) const INVALID: Option<ApiErrorCode> = Some(ApiErrorCode::LinkInvalid);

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

pub(super) fn guest_invite(level: GuestLevel) -> Result<NewGuestInvite> {
    Ok(NewGuestInvite {
        level,
        label: InviteLabel::try_from("Gus".to_owned())?,
        lifetime: InviteLifetime::Week,
    })
}

pub(super) async fn page_invites(db: &Db, reader: &Scope, page: PageId) -> Result<Vec<Invite>> {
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
    assert_eq!(log(&test_db, world.a.id).await?, ["page_invite_created"]);

    let shown = db.preview_invite(&link(1), None).await?;
    assert_eq!(
        (shown.grant, shown.expires_at),
        (InvitePreviewGrant::Page, made.expires_at)
    );
    // The same for somebody who is in the workspace already, for whom it is of use as well.
    let admin = session(&db, &world.a.admin).await?;
    let shown = db.preview_invite(&link(1), admin.as_ref()).await?;
    assert_eq!(shown.grant, InvitePreviewGrant::Page);
    assert!(matches!(shown.viewer, InviteViewer::Member { .. }));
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
            "page_invite_created",
            "page_invite_link_renewed",
            "page_invite_revoked"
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
    assert_eq!(log, ["page_invite_created", "member_joined guest"]);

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
