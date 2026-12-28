//! The spaces that come with a workspace and with a membership.

use anyhow::{Context as _, Result};
use zettel_api::{
    AccessChangeConsent, AccessLevel, Grantee, InstanceRole, InviteRole, MovePage, NewWorkspace,
    PageOrder, ParentRef, RestrictKeep, SpaceKind, TakeoverReason, TokenScope, WorkspaceName,
    WorkspaceRole, WorkspaceSlug,
};
use zettel_db::{Committed, Db, Invitee, Readers, WorkspaceSignal};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, PageWorld, Tree, World};

use super::invites::{invite, link};
use super::{announced, log, people_changed};
use crate::access::{person, sees, set, touches};
use crate::support::{by_a_rule, scope, session, world};

const PRIVATE: &str = "space Private full";

/// `owner pages` for every private space of workspace A, whoever can open it: whose it is, or `nobody`, and
/// how many pages are in it.
async fn private_spaces(test_db: &TestDb, world: &World) -> Result<Vec<String>> {
    let sql = "SELECT concat_ws(' ', coalesce(u.display_name, 'nobody'),
                      (SELECT count(*) FROM pages p WHERE p.space_id = s.id))
                 FROM spaces s LEFT JOIN users u ON u.id = s.owner_id
                WHERE s.workspace_id = $1::uuid AND s.kind = 'private' ORDER BY 1";
    let spaces = test_db.texts(sql, &[&world.a.id.0.to_string()]).await?;
    Ok(spaces.into_iter().flatten().collect())
}

/// Lets `actor` into workspace A with an invite for `role`.
async fn let_in(db: &Db, world: &World, actor: &Actor, role: InviteRole, n: u8) -> Result<()> {
    let owner = scope(db, &world.a.owner, world.a.id).await?;
    invite(db, &owner, role, n).await?;
    let current = session(db, actor).await?.context("signed in")?;
    db.accept_invite(&link(n), Invitee::Current(&current))
        .await?;
    Ok(())
}

#[tokio::test]
async fn a_new_workspace_has_a_space_for_everyone_and_one_for_its_owner() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let admin = session(&db, &world.instance_admin)
        .await?
        .context("signed in")?;
    let new = NewWorkspace {
        name: WorkspaceName::try_from("Family".to_owned())?,
        slug: WorkspaceSlug::try_from("family".to_owned())?,
    };
    let made = db
        .create_workspace(&admin.instance_admin().context("an admin")?, &new)
        .await?;
    let owner = scope(&db, &world.instance_admin, made.id).await?;
    let spaces = db.spaces(&owner).await?;
    let [general, private] = &spaces[..] else {
        anyhow::bail!("not two: {spaces:?}");
    };
    assert_eq!(
        (general.name.as_str(), general.kind),
        ("General", SpaceKind::Team)
    );
    let mine = Some(world.instance_admin.id);
    assert_eq!(
        (private.name.as_str(), private.kind),
        ("Private", SpaceKind::Private { owner: mine })
    );
    assert_eq!(
        (general.level, private.level),
        (AccessLevel::Full, AccessLevel::Full)
    );

    // Whoever comes later may edit in the first one, and has a private one that is not this one.
    invite(&db, &owner, InviteRole::Admin, 1).await?;
    let ana = session(&db, &world.outsider).await?.context("signed in")?;
    db.accept_invite(&link(1), Invitee::Current(&ana)).await?;
    let ana = scope(&db, &world.outsider, made.id).await?;
    assert_eq!(
        sees(&test_db, &db, &ana).await?,
        ["space General edit", PRIVATE]
    );
    assert_eq!(
        db.spaces(&ana).await?[1].kind,
        SpaceKind::Private {
            owner: Some(world.outsider.id)
        }
    );
    assert_eq!(db.spaces(&owner).await?, spaces, "nobody else sees it");
    test_db.close().await
}

/// The one place that adds a membership does it, so the group of a provider is like an invite.
#[tokio::test]
async fn everybody_who_joins_gets_a_private_space_but_guests() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let newcomer = async |name: &str| Actor::create(test_db.pool(), name, InstanceRole::User).await;
    let mut signals = db.signals();
    for (n, (role, seen)) in [
        (InviteRole::Member, vec![PRIVATE]),
        (InviteRole::Admin, vec![PRIVATE]),
        (InviteRole::Guest, vec![]),
    ]
    .into_iter()
    .enumerate()
    {
        let by_group = newcomer(&format!("Cy{n}")).await?;
        by_a_rule(
            (&test_db, &db),
            by_group.id,
            &format!("a:{}", role.as_str()),
        )
        .await?;
        let by_invite = newcomer(&format!("Di{n}")).await?;
        let_in(&db, &world, &by_invite, role, u8::try_from(n)? + 1).await?;
        for actor in [&by_group, &by_invite] {
            let joined = scope(&db, actor, world.a.id).await?;
            assert_eq!(sees(&test_db, &db, &joined).await?, seen, "{role:?}");
        }
        let told = [&by_group, &by_invite].map(|actor| people_changed(world.a.id, actor.id));
        assert_eq!(announced(&mut signals), told);
    }
    assert_eq!(
        private_spaces(&test_db, &world).await?,
        ["Cy0 0", "Cy1 0", "Di0 0", "Di1 0"]
    );
    test_db.close().await
}

#[tokio::test]
async fn a_guest_gets_a_private_space_with_the_role_and_keeps_it_without() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let guest = scope(&db, &world.a.guest, world.a.id).await?;
    let mut signals = db.signals();
    db.change_role(&owner, world.a.guest.id, WorkspaceRole::Member)
        .await?;
    assert_eq!(sees(&test_db, &db, &guest).await?, [PRIVATE]);
    // They may have a window open, which has to show the new space.
    let list =
        "SELECT l.id FROM access_lists l JOIN spaces s ON s.id = l.space_id WHERE s.owner_id = $1";
    let list = sqlx::query_scalar(list)
        .bind(world.a.guest.id.0)
        .fetch_one(test_db.pool())
        .await?;
    let told = Committed::Workspace {
        id: world.a.id,
        signals: vec![
            WorkspaceSignal::SpacesChanged(zettel_api::AccessListId(list)),
            WorkspaceSignal::MembersChanged,
            touches(&[&world.a.guest]),
        ],
    };
    assert_eq!(announced(&mut signals), [told]);

    for (role, seen) in [
        (WorkspaceRole::Admin, PRIVATE),
        // They may still write in it.
        (WorkspaceRole::Guest, "space Private edit"),
        (WorkspaceRole::Member, PRIVATE),
    ] {
        db.change_role(&owner, world.a.guest.id, role).await?;
        assert_eq!(sees(&test_db, &db, &guest).await?, [seen], "{role:?}");
        assert_eq!(
            private_spaces(&test_db, &world).await?,
            ["guest-a 0"],
            "{role:?}"
        );
    }
    test_db.close().await
}

#[tokio::test]
async fn a_private_space_goes_with_its_owner_unless_there_is_something_in_it() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let tree = Tree::new(&test_db, &world.a);
    let empty = tree.private_space(&world.a.admin).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    // An admin who has taken it over may have made one. It must not outlive the space unseen.
    world
        .a
        .space_token(&test_db, &world.a.owner, TokenScope::Read, empty.id)
        .await?;
    let token = "SELECT id FROM api_tokens WHERE space_id IS NOT NULL";
    let token: uuid::Uuid = sqlx::query_scalar(token).fetch_one(test_db.pool()).await?;
    let mut signals = db.signals();
    db.remove_member(&owner, world.a.admin.id).await?;
    assert_eq!(private_spaces(&test_db, &world).await?, ["member-a 1"]);
    let told = Committed::Workspace {
        id: world.a.id,
        signals: vec![
            WorkspaceSignal::TokenEnded(zettel_api::ApiTokenId(token)),
            WorkspaceSignal::SpacesChanged(empty.list),
            WorkspaceSignal::AccessChanged(Readers::Of(vec![empty.list])),
            WorkspaceSignal::MembersChanged,
            touches(&[&world.a.admin]),
        ],
    };
    assert_eq!(announced(&mut signals), [told]);

    // What is in the trash is not lost either.
    tree.trash(pages.diary).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    db.remove_member(&member, world.a.member.id).await?;
    assert_eq!(private_spaces(&test_db, &world).await?, ["nobody 1"]);
    assert!(
        !sees(&test_db, &db, &owner)
            .await?
            .iter()
            .any(|line| line.contains("Private"))
    );

    // Coming back does not give them the old one.
    let_in(&db, &world, &world.a.member, InviteRole::Member, 1).await?;
    assert_eq!(
        private_spaces(&test_db, &world).await?,
        ["member-a 0", "nobody 1"]
    );
    let back = sees(
        &test_db,
        &db,
        &scope(&db, &world.a.member, world.a.id).await?,
    )
    .await?;
    assert!(back.contains(&PRIVATE.to_owned()), "{back:?}");
    assert!(
        !back.iter().any(|line| line.starts_with("Diary")),
        "{back:?}"
    );
    test_db.close().await
}

/// Whoever is no guest is alone on the default list of their private space.
const NOT_ALONE: &str = "SELECT s.id::text FROM spaces s
      JOIN memberships m ON m.workspace_id = s.workspace_id AND m.user_id = s.owner_id
      JOIN access_lists l ON l.space_id = s.id AND l.page_id IS NULL
      JOIN access_grants g ON g.access_list_id = l.id
     WHERE s.kind = 'private' AND m.role <> 'guest' AND g.user_id IS DISTINCT FROM s.owner_id";

/// Who is on which list, but for the default list of the member's private space.
async fn other_lists(test_db: &TestDb, pages: &PageWorld) -> Result<Vec<Option<String>>> {
    let sql = "SELECT concat_ws(' ', access_list_id, user_id, group_id, level) FROM access_grants
                WHERE access_list_id <> $1::uuid ORDER BY 1";
    test_db
        .texts(sql, &[&pages.private.list.0.to_string()])
        .await
}

/// An admin made them a guest, took over what was nobody's then, and makes them a member again: whatever
/// role they come back with, the admin is out of the space. No other list changes: pages that were shared one
/// by one stay shared, and one that the admin restricted stays with the admin.
#[tokio::test]
async fn whoever_is_a_member_again_is_alone_in_their_private_space() -> Result<()> {
    for role in [
        WorkspaceRole::Member,
        WorkspaceRole::Admin,
        WorkspaceRole::Owner,
    ] {
        let (test_db, world, db) = world().await?;
        let pages = PageWorld::create(&test_db, &world.a).await?;
        let a = &world.a;
        let tree = Tree::new(&test_db, a);
        let shared = tree.page(pages.private.top(), "Shared").await?;
        let shared_list = tree.extend(shared).await?;
        tree.grant(shared_list, person(&a.owner), AccessLevel::View)
            .await?;
        let (owner, member) = (
            scope(&db, &a.owner, a.id).await?,
            scope(&db, &a.member, a.id).await?,
        );
        let before = sees(&test_db, &db, &member).await?;
        db.change_role(&owner, a.member.id, WorkspaceRole::Guest)
            .await?;
        let why = TakeoverReason::try_from("Bob is a guest now".to_owned())?;
        db.take_over(&owner, pages.private.list, &why).await?;
        // The admin shuts them out of a page of theirs.
        db.restrict_page(&owner, pages.diary, RestrictKeep::OnlyMe)
            .await?;
        assert!(
            !sees(&test_db, &db, &member)
                .await?
                .contains(&"Diary edit".to_owned())
        );

        let mut signals = db.signals();
        let lists = other_lists(&test_db, &pages).await?;
        db.change_role(&owner, a.member.id, role).await?;
        assert_eq!(test_db.texts(NOT_ALONE, &[]).await?, [], "{role:?}");
        assert_eq!(other_lists(&test_db, &pages).await?, lists, "{role:?}");
        let mut expected = before;
        expected.retain(|line| line != "Diary full");
        assert_eq!(sees(&test_db, &db, &member).await?, expected, "{role:?}");
        let seen = sees(&test_db, &db, &owner).await?;
        assert!(
            !seen.iter().any(|line| line.contains("Private")),
            "{seen:?}"
        );
        assert!(seen.contains(&"Shared view".to_owned()), "{seen:?}");
        let told = announced(&mut signals);
        let Some(Committed::Workspace { signals: told, .. }) = told.first() else {
            anyhow::bail!("nothing was announced");
        };
        assert!(told.contains(&touches(&[&a.owner])), "{told:?}");
        let log = log(&test_db, a.id).await?;
        assert_eq!(
            log.iter()
                .filter(|line| *line == "private_space_returned")
                .count(),
            1
        );
        test_db.close().await?;
    }
    Ok(())
}

/// Nobody was in it, so there is nothing to give back and nothing to log.
#[tokio::test]
async fn a_private_space_that_nobody_took_over_is_not_given_back() -> Result<()> {
    let (test_db, world, db) = world().await?;
    PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    for role in [WorkspaceRole::Guest, WorkspaceRole::Member] {
        db.change_role(&owner, world.a.member.id, role).await?;
    }
    let log = log(&test_db, world.a.id).await?;
    assert_eq!(log.len(), 2, "{log:?}");
    test_db.close().await
}

/// Why the admin who took over Bob's space has full access to Carol's page in it, or has none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    NobodyTookItOver,
    None,
    ViewOnly,
    GiftFromCarol,
    GroupWithoutBob,
    /// Carol has let Bob in as well.
    GroupWithBob,
    Everyone,
    /// The admin took her page over too.
    CarolHasLeft,
}

/// What Bob can do with Carol's page before and after an admin makes him a guest and a member again. She
/// restricted it to herself below a page of his, which he moves into his private space then.
async fn detour(way: Way) -> Result<[Option<AccessLevel>; 2]> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let (a, tree) = (&world.a, Tree::new(&test_db, &world.a));
    let bob = &a.member;
    let carol = a.person(&test_db, "Carol", WorkspaceRole::Member).await?;
    let plan = tree.page(pages.team.top(), "Bob's plan").await?;
    let plan_list = tree.extend(plan).await?;
    tree.grant(plan_list, person(bob), AccessLevel::Full)
        .await?;
    let below = ParentRef::Page { page_id: plan };
    let hers = tree.by(&carol).page(below, "Carol's").await?;
    let hers_list = tree.restrict(hers).await?;
    tree.grant(hers_list, person(&carol), AccessLevel::Full)
        .await?;
    let without_bob = a.group_of(&test_db, "Without", &[&a.admin]).await?;
    let with_bob = a.group_of(&test_db, "With", &[&a.admin, bob]).await?;
    let given = match way {
        Way::NobodyTookItOver | Way::None | Way::CarolHasLeft => None,
        Way::ViewOnly => Some((person(&a.admin), AccessLevel::View)),
        Way::GiftFromCarol => Some((person(&a.admin), AccessLevel::Full)),
        Way::GroupWithoutBob => {
            let group_id = without_bob;
            Some((Grantee::Group { group_id }, AccessLevel::Full))
        }
        Way::GroupWithBob => {
            let group_id = with_bob;
            Some((Grantee::Group { group_id }, AccessLevel::Full))
        }
        Way::Everyone => Some((Grantee::Everyone, AccessLevel::Full)),
    };
    if let Some((to, level)) = given {
        let by_carol = scope(&db, &carol, a.id).await?;
        db.set_page_grant(&by_carol, hers, set(to, level)).await?;
    }
    let by_bob = scope(&db, bob, a.id).await?;
    let to = MovePage {
        parent: pages.private.top(),
        order: PageOrder::Last,
        access_change: AccessChangeConsent::Accept,
    };
    db.move_page(&by_bob, plan, &to).await?;
    let find = async || {
        let found = db.page_access(&by_bob, hers, AccessLevel::View).await;
        found.ok().map(|access| access.level())
    };
    let before = find().await;

    let (owner, admin) = (
        scope(&db, &a.owner, a.id).await?,
        scope(&db, &a.admin, a.id).await?,
    );
    let why = TakeoverReason::try_from("Bob is a guest now".to_owned())?;
    if way == Way::CarolHasLeft {
        db.remove_member(&owner, carol.id).await?;
        db.take_over(&admin, hers_list, &why).await?;
    }
    db.change_role(&owner, bob.id, WorkspaceRole::Guest).await?;
    if way != Way::NobodyTookItOver {
        db.take_over(&admin, pages.private.list, &why).await?;
    }
    let lists = other_lists(&test_db, &pages).await?;
    db.change_role(&owner, bob.id, WorkspaceRole::Member)
        .await?;
    assert_eq!(test_db.texts(NOT_ALONE, &[]).await?, [], "{way:?}");
    assert_eq!(other_lists(&test_db, &pages).await?, lists, "{way:?}");
    let after = find().await;
    test_db.close().await?;
    Ok([before, after])
}

/// Whatever the admin has who took his space over: that is no word from Carol that Bob may come in.
#[tokio::test]
async fn coming_back_opens_no_page_that_somebody_else_has_restricted() -> Result<()> {
    for (way, bob_has) in [
        (Way::NobodyTookItOver, None),
        (Way::None, None),
        (Way::ViewOnly, None),
        (Way::GiftFromCarol, None),
        (Way::GroupWithoutBob, None),
        (Way::CarolHasLeft, None),
        // She let him in herself, and he has what he had.
        (Way::GroupWithBob, Some(AccessLevel::Full)),
        (Way::Everyone, Some(AccessLevel::Full)),
    ] {
        assert_eq!(detour(way).await?, [bob_has; 2], "{way:?}");
    }
    Ok(())
}
