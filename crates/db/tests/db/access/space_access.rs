//! Who can open a space: seeing it, and changing it.

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::{
    AccessLevel, ApiErrorCode, Grantee, GroupId, SpaceAccessEntry, TokenScope, UserId,
    WorkspaceRole,
};
use zettel_db::{Committed, Readers, WorkspaceSignal};
use zettel_test_support::fixtures::{PageWorld, Tree};

use super::{person, remove, sees, set, touches};
use crate::support::{handle, scope, token_scope, world};
use crate::tenancy::{announced, code, log};

fn lines(entries: &[SpaceAccessEntry]) -> Vec<(&str, Grantee, AccessLevel)> {
    let line = |entry: &SpaceAccessEntry| (entry.grantee, entry.level);
    let named = entries
        .iter()
        .map(|entry| (entry.name.as_str(), line(entry)));
    named
        .map(|(name, (who, level))| (name, who, level))
        .collect()
}

#[tokio::test]
async fn whoever_can_open_a_space_sees_who_else_can() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let tree = Tree::new(&test_db, &world.a);
    let group_id = world
        .a
        .group_of(&test_db, "Book club", &[&world.a.guest])
        .await?;
    let club = Grantee::Group { group_id };
    tree.grant(pages.team.list, club, AccessLevel::View).await?;
    // From when they were a member. It is not what they can do.
    tree.grant(pages.team.list, person(&world.a.guest), AccessLevel::Full)
        .await?;
    let expected = [
        ("owner-a", person(&world.a.owner), AccessLevel::Full),
        ("Workspace a", Grantee::Everyone, AccessLevel::Edit),
        ("guest-a", person(&world.a.guest), AccessLevel::Edit),
        ("Book club", club, AccessLevel::View),
    ];
    for actor in [&world.a.owner, &world.a.member] {
        let reader = scope(&db, actor, world.a.id).await?;
        let sharing = db.space_sharing(&reader, pages.team.id).await?;
        assert_eq!(lines(&sharing.entries), expected);
        let hidden = db.space_sharing(&reader, pages.closed.id).await;
        assert_eq!(
            code(hidden),
            Some(ApiErrorCode::NotFound),
            "{}",
            actor.email
        );
    }
    test_db.close().await
}

/// What each of them can open, before and after.
#[tokio::test]
async fn sharing_a_space_opens_it_with_its_pages_and_unsharing_closes_it() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let guest = scope(&db, &world.a.guest, world.a.id).await?;
    let before = [
        sees(&test_db, &db, &member).await?,
        sees(&test_db, &db, &guest).await?,
    ];
    let mut signals = db.signals();
    let (board, who) = (pages.closed.id, person(&world.a.guest));
    db.set_space_grant(&admin, board, set(who, AccessLevel::Comment))
        .await?;
    let told = Committed::Workspace {
        id: world.a.id,
        signals: vec![touches(&[&world.a.guest])],
    };
    assert_eq!(announced(&mut signals), [told]);
    assert_eq!(log(&test_db, world.a.id).await?, ["space_access_changed"]);
    assert_eq!(
        sees(&test_db, &db, &guest).await?,
        [
            "space Board comment",
            "Minutes comment",
            "Notes for Gus comment"
        ]
    );
    assert_eq!(
        sees(&test_db, &db, &member).await?,
        before[0],
        "nobody else"
    );

    db.set_space_grant(&admin, board, set(who, AccessLevel::View))
        .await?;
    drop(announced(&mut signals));
    db.set_space_grant(&admin, board, set(Grantee::Everyone, AccessLevel::View))
        .await?;
    let told = Committed::Workspace {
        id: world.a.id,
        signals: vec![WorkspaceSignal::AccessChanged(Readers::Everyone)],
    };
    assert_eq!(announced(&mut signals), [told]);
    let seen = sees(&test_db, &db, &member).await?;
    assert!(seen.contains(&"space Board view".to_owned()), "{seen:?}");
    assert!(
        seen.contains(&"Minutes edit".to_owned()),
        "a page may give more: {seen:?}"
    );
    let seen = sees(&test_db, &db, &guest).await?;
    assert_eq!(seen[..2], ["space Board view", "Minutes view"], "lowered");

    for grantee in [who, Grantee::Everyone, Grantee::Everyone] {
        db.set_space_grant(&admin, board, remove(grantee)).await?;
    }
    let after = [
        sees(&test_db, &db, &member).await?,
        sees(&test_db, &db, &guest).await?,
    ];
    assert_eq!(after, before);
    test_db.close().await
}

#[tokio::test]
async fn a_space_is_not_shared_with_somebody_who_is_not_there() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let before = crate::tenancy::tenant_rows(&test_db, world.a.id).await?;
    let (user_id, group_id) = (UserId::generate(), GroupId::generate());
    for grantee in [
        person(&world.outsider),
        person(&world.b.member),
        Grantee::User { user_id },
        Grantee::Group {
            group_id: world.b.group,
        },
        Grantee::Group { group_id },
    ] {
        for wish in [set(grantee, AccessLevel::View), remove(grantee)] {
            let refused = db.set_space_grant(&owner, pages.team.id, wish).await;
            assert_eq!(code(refused), Some(ApiErrorCode::NotFound), "{wish:?}");
        }
    }
    let full = set(person(&world.a.guest), AccessLevel::Full);
    let refused = db.set_space_grant(&owner, pages.team.id, full).await;
    assert_eq!(code(refused), Some(ApiErrorCode::Conflict));
    assert_eq!(
        crate::tenancy::tenant_rows(&test_db, world.a.id).await?,
        before
    );
    test_db.close().await
}

/// By themselves, by lowering, and with a guest or an empty group left, who are no help.
#[tokio::test]
async fn somebody_always_has_full_access_to_a_space() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let a = &world.a;
    let owner = scope(&db, &a.owner, a.id).await?;
    let me = person(&a.owner);
    let last = Some(ApiErrorCode::LastFullAccess);
    let guests = a.group_of(&test_db, "Guests", &[&a.guest]).await?;
    let nobody = a.group_of(&test_db, "Nobody", &[]).await?;
    let staff = a.group_of(&test_db, "Crew", &[&a.guest, &a.member]).await?;
    for group_id in [guests, nobody] {
        let group = Grantee::Group { group_id };
        db.set_space_grant(&owner, pages.team.id, set(group, AccessLevel::Full))
            .await?;
    }
    for wish in [remove(me), set(me, AccessLevel::Edit)] {
        let refused = db.set_space_grant(&owner, pages.team.id, wish).await;
        assert_eq!(code(refused), last, "{wish:?}");
    }
    assert_eq!(db.spaces(&owner).await?[0].level, AccessLevel::Full);

    let staff = Grantee::Group { group_id: staff };
    db.set_space_grant(&owner, pages.team.id, set(staff, AccessLevel::Full))
        .await?;
    db.set_space_grant(&owner, pages.team.id, remove(me))
        .await?;
    assert_eq!(db.spaces(&owner).await?[0].level, AccessLevel::Edit);
    let member = scope(&db, &a.member, a.id).await?;
    let refused = db
        .set_space_grant(&member, pages.team.id, remove(staff))
        .await;
    assert_eq!(code(refused), last);
    let everyone = set(Grantee::Everyone, AccessLevel::Full);
    db.set_space_grant(&member, pages.team.id, everyone).await?;
    db.set_space_grant(&member, pages.team.id, remove(staff))
        .await?;
    test_db.close().await
}

/// With two handles, as two servers would have them, so that they really meet in the database.
#[tokio::test]
async fn two_people_who_remove_each_other_leave_one_with_full_access() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let tree = Tree::new(&test_db, &world.a);
    let (owner, admin) = (&world.a.owner, &world.a.admin);
    tree.grant(pages.team.list, person(admin), AccessLevel::Full)
        .await?;
    let mut both = JoinSet::new();
    for (by, whom) in [(owner, admin), (admin, owner)] {
        let (db, whom) = (handle(&test_db), person(whom));
        let by = scope(&db, by, world.a.id).await?;
        let space = pages.team.id;
        both.spawn(async move { code(db.set_space_grant(&by, space, remove(whom)).await) });
    }
    let mut outcomes = Vec::new();
    while let Some(done) = both.join_next().await {
        outcomes.push(done?);
    }
    outcomes.sort_by_key(Option::is_some);
    // Whoever comes second may only edit by then.
    assert_eq!(outcomes, [None, Some(ApiErrorCode::Forbidden)]);
    let sharing = db
        .space_sharing(&scope(&db, owner, world.a.id).await?, pages.team.id)
        .await?;
    let full = sharing
        .entries
        .iter()
        .filter(|entry| entry.level == AccessLevel::Full);
    assert_eq!(full.count(), 1);
    test_db.close().await
}

#[tokio::test]
async fn sharing_a_space_takes_full_access_and_a_token_that_may_share() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let wish = set(person(&world.a.guest), AccessLevel::View);
    let forbidden = Some(ApiErrorCode::Forbidden);
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    assert_eq!(
        code(db.set_space_grant(&admin, pages.team.id, wish).await),
        forbidden
    );
    for (word, expected) in [(TokenScope::Write, forbidden), (TokenScope::Full, None)] {
        let program = token_scope(&test_db, &db, &world.a, &world.a.owner, word).await?;
        let shared = db.set_space_grant(&program, pages.team.id, wish).await;
        assert_eq!(code(shared), expected);
    }
    test_db.close().await
}

/// The owner is made a guest while their request waits, so they have full access no more.
#[tokio::test]
async fn access_counts_as_it_is_when_the_change_is_made() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let mut lock = test_db.pool().begin().await?;
    sqlx::query("SELECT 1 FROM workspaces WHERE id = $1 FOR NO KEY UPDATE")
        .bind(world.a.id.0)
        .execute(&mut *lock)
        .await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let mut waiting = JoinSet::new();
    let (space, wish) = (
        pages.team.id,
        set(person(&world.a.guest), AccessLevel::View),
    );
    let sharing = db.clone();
    waiting.spawn(async move { code(sharing.set_space_grant(&owner, space, wish).await) });
    crate::tenancy::until_waiting(&test_db, 1).await?;
    sqlx::query("UPDATE memberships SET role = $2 WHERE user_id = $1")
        .bind(world.a.owner.id.0)
        .bind(WorkspaceRole::Guest.as_str())
        .execute(&mut *lock)
        .await?;
    lock.commit().await?;
    let outcome = waiting.join_next().await.context("no task")??;
    assert_eq!(outcome, Some(ApiErrorCode::Forbidden));
    test_db.close().await
}
