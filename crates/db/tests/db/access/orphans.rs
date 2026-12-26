//! What is left when the last person with full access is gone, and how an admin takes it over.

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::{
    AccessLevel, AccessListId, ApiErrorCode, Grantee, OrphanPlace, OrphanedAccess, ParentRef,
    TakeoverReason, UserId, WorkspaceRole,
};
use zettel_db::{Committed, Db, Scope, WorkspaceSignal};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{PageWorld, Tree, World};

use super::{person, remove, sees, set};
use crate::support::{run, scope, world};
use crate::tenancy::{announced, code, log, tenant_rows};

fn why() -> Result<TakeoverReason> {
    Ok(TakeoverReason::try_from("Ana has left".to_owned())?)
}

/// The list of the page that nobody has had from the beginning is left out.
async fn orphans(db: &Db, admin: &Scope, pages: &PageWorld) -> Result<Vec<OrphanedAccess>> {
    let all = db.orphans(admin).await?.into_iter();
    Ok(all
        .filter(|orphan| orphan.access_list_id != pages.orphaned_list)
        .collect())
}

fn last_owner(orphan: &OrphanedAccess) -> Option<UserId> {
    orphan.last_owner.as_ref().map(|person| person.user_id)
}

#[tokio::test]
async fn whatever_had_its_last_full_access_removed_is_listed_without_a_title() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    PageWorld::create(&test_db, &world.b).await?;
    let tree = Tree::new(&test_db, &world.a);
    let below = |page_id| ParentRef::Page { page_id };
    // Two pages that go with `Salaries`, one of them in the trash and one with a list that adds to it.
    let item = tree.page(below(pages.restricted), "Item").await?;
    let adding = tree.page(below(pages.restricted), "Adding").await?;
    let adding_list = tree.extend(adding).await?;
    tree.grant(adding_list, person(&world.a.owner), AccessLevel::View)
        .await?;
    tree.trash(item).await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let known = db.orphans(&admin).await?;
    let [left] = &known[..] else {
        anyhow::bail!("not one: {known:?}");
    };
    assert_eq!(
        (left.access_list_id, left.page_count),
        (pages.orphaned_list, 1)
    );
    assert_eq!(left.last_owner, None);

    db.remove_member(&admin, world.a.member.id).await?;
    let mut now = orphans(&db, &admin, &pages).await?;
    now.sort_by_key(|orphan| orphan.page_count);
    let [diary, salaries] = &now[..] else {
        anyhow::bail!("not two: {now:?}");
    };
    assert_eq!(
        diary.place,
        OrphanPlace::Space {
            space_id: pages.private.id
        }
    );
    assert_eq!(
        (diary.access_list_id, diary.page_count),
        (pages.private.list, 1)
    );
    assert_eq!(
        salaries.place,
        OrphanPlace::Page {
            page_id: pages.restricted
        }
    );
    assert_eq!(
        (salaries.access_list_id, salaries.page_count),
        (pages.restricted_list, 3)
    );
    for orphan in [diary, salaries] {
        let last = orphan.last_owner.as_ref().context("nobody")?;
        assert_eq!(
            (last.user_id, last.display_name.as_str()),
            (world.a.member.id, "member-a")
        );
    }
    let answer = format!("{now:?}");
    for hidden in ["Diary", "Salaries", "Private", "Item", "Adding"] {
        assert!(!answer.contains(hidden), "{hidden} is in {answer}");
    }

    for actor in [&world.a.guest, &world.both] {
        let reader = scope(&db, actor, world.a.id).await?;
        let expected = (actor.id == world.a.guest.id).then_some(ApiErrorCode::Forbidden);
        assert_eq!(code(db.orphans(&reader).await), expected);
        assert_eq!(
            code(
                db.take_over(&reader, AccessListId::generate(), &why()?)
                    .await
            )
            .is_some(),
            true
        );
    }
    test_db.close().await
}

/// A group with somebody in it who could use full access holds it; a guest could not.
#[tokio::test]
async fn a_group_holds_a_page_while_there_is_a_member_in_it_who_is_no_guest() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let a = &world.a;
    let crew = a
        .group_of(&test_db, "Crew", &[&a.admin, &a.guest, &world.both])
        .await?;
    let member = scope(&db, &a.member, a.id).await?;
    let owner = scope(&db, &a.owner, a.id).await?;
    let full = set(Grantee::Group { group_id: crew }, AccessLevel::Full);
    db.set_page_grant(&member, pages.restricted, full).await?;
    db.set_page_grant(&member, pages.restricted, remove(person(&a.member)))
        .await?;
    db.remove_group_member(&owner, crew, a.admin.id).await?;
    assert_eq!(orphans(&db, &owner, &pages).await?, []);
    db.remove_group_member(&owner, crew, world.both.id).await?;
    let now = orphans(&db, &owner, &pages).await?;
    assert_eq!(now.len(), 1);
    assert_eq!(
        (now[0].access_list_id, last_owner(&now[0])),
        (pages.restricted_list, Some(world.both.id))
    );

    // Somebody joins the group, so it is held again, and then the whole group goes.
    db.add_group_member(&owner, crew, a.admin.id).await?;
    assert_eq!(orphans(&db, &owner, &pages).await?, []);
    db.delete_group(&owner, crew).await?;
    let now = orphans(&db, &owner, &pages).await?;
    assert_eq!(
        (now.len(), last_owner(&now[0])),
        (1, None),
        "nobody in particular"
    );
    test_db.close().await
}

/// Also when somebody leaves afterwards who has nothing to do with it.
#[tokio::test]
async fn the_last_owner_is_who_left_last_and_not_who_leaves_later() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let a = &world.a;
    let owner = scope(&db, &a.owner, a.id).await?;
    let member = scope(&db, &a.member, a.id).await?;
    let admin = set(person(&a.admin), AccessLevel::Full);
    db.set_page_grant(&member, pages.restricted, admin).await?;
    // The member leaves the page to the admin, but not their private space.
    db.change_role(&owner, a.member.id, WorkspaceRole::Guest)
        .await?;
    let now = orphans(&db, &owner, &pages).await?;
    assert_eq!(now.len(), 1);
    assert_eq!(
        (now[0].access_list_id, last_owner(&now[0])),
        (pages.private.list, Some(a.member.id))
    );

    // `Board` and `Salaries` have the admin alone.
    db.change_role(&owner, a.admin.id, WorkspaceRole::Guest)
        .await?;
    let by_list = async || -> Result<Vec<(AccessListId, Option<UserId>)>> {
        let mut now: Vec<_> = db
            .orphans(&owner)
            .await?
            .iter()
            .map(|o| (o.access_list_id, last_owner(o)))
            .collect();
        now.sort();
        Ok(now)
    };
    let mut expected = vec![
        (pages.orphaned_list, None),
        (pages.private.list, Some(a.member.id)),
        (pages.restricted_list, Some(a.admin.id)),
        (pages.closed.list, Some(a.admin.id)),
    ];
    expected.sort();
    assert_eq!(by_list().await?, expected);
    // Somebody who never had anything to do with them, and those who did, as guests.
    for actor in [&world.both, &a.member, &a.admin] {
        db.remove_member(&owner, actor.id).await?;
        assert_eq!(by_list().await?, expected, "after {}", actor.email);
    }
    test_db.close().await
}

/// Access is only asleep then: an admin of the server can wake it.
#[tokio::test]
async fn what_only_a_disabled_account_has_is_no_orphan() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let disable = "UPDATE users SET disabled_at = now() WHERE id = $1";
    run(test_db.pool(), disable, &world.a.member).await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    assert_eq!(orphans(&db, &admin, &pages).await?, []);
    let taken = db.take_over(&admin, pages.restricted_list, &why()?).await;
    assert_eq!(code(taken), Some(ApiErrorCode::NotFound));
    test_db.close().await
}

/// Leaves `Salaries` and `Diary` without anybody.
async fn left_behind(test_db: &TestDb, world: &World, db: &Db) -> Result<PageWorld> {
    let pages = PageWorld::create(test_db, &world.a).await?;
    let member = scope(db, &world.a.member, world.a.id).await?;
    db.remove_member(&member, world.a.member.id).await?;
    Ok(pages)
}

#[tokio::test]
async fn an_admin_takes_over_what_is_left_and_nothing_else() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = left_behind(&test_db, &world, &db).await?;
    let b = PageWorld::create(&test_db, &world.b).await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let before = sees(&test_db, &db, &admin).await?;
    assert!(
        !before.iter().any(|line| line.starts_with("Salaries")),
        "{before:?}"
    );
    let rows = tenant_rows(&test_db, world.a.id).await?;
    // Held by the owner, and by the admin; an extending one below another; of B; and unknown.
    for list in [
        pages.empty.list,
        pages.team.list,
        pages.closed.list,
        pages.extended_list,
        b.orphaned_list,
        AccessListId::generate(),
    ] {
        let refused = db.take_over(&admin, list, &why()?).await;
        assert_eq!(code(refused), Some(ApiErrorCode::NotFound));
    }
    let guest = scope(&db, &world.a.guest, world.a.id).await?;
    let refused = db.take_over(&guest, pages.restricted_list, &why()?).await;
    assert_eq!(code(refused), Some(ApiErrorCode::Forbidden));
    assert_eq!(tenant_rows(&test_db, world.a.id).await?, rows);

    let mut signals = db.signals();
    db.take_over(&admin, pages.restricted_list, &why()?).await?;
    let told = Committed::Workspace {
        id: world.a.id,
        signals: vec![WorkspaceSignal::AccessChanged],
    };
    assert_eq!(announced(&mut signals), [told]);
    let log = log(&test_db, world.a.id).await?;
    assert_eq!(
        log.last().map(String::as_str),
        Some("access_taken_over Ana has left")
    );
    let subject = "SELECT subject_id::text FROM audit_log WHERE action = 'access_taken_over'
                      AND actor_id = $1::uuid";
    let subject = test_db
        .texts(subject, &[&world.a.admin.id.0.to_string()])
        .await?;
    assert_eq!(subject, [Some(pages.restricted_list.0.to_string())]);

    let mut expected = before.clone();
    expected.push("Salaries full".to_owned());
    expected.sort();
    let mut now = sees(&test_db, &db, &admin).await?;
    now.sort();
    assert_eq!(now, expected, "one page, and not the diary");
    let again = db.take_over(&admin, pages.restricted_list, &why()?).await;
    assert_eq!(code(again), Some(ApiErrorCode::NotFound));
    let left = db.orphans(&admin).await?;
    assert!(
        left.iter()
            .all(|orphan| orphan.access_list_id != pages.restricted_list)
    );

    // Who had it before is forgotten: it is the admin's now.
    let last = "SELECT last_owner_id::text FROM access_lists WHERE id = $1::uuid";
    let last = test_db
        .texts(last, &[&pages.restricted_list.0.to_string()])
        .await?;
    assert_eq!(last, [None]);
    test_db.close().await
}

/// It stays private, and is not in anybody else's list of spaces.
#[tokio::test]
async fn a_private_space_that_was_left_can_be_taken_over() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = left_behind(&test_db, &world, &db).await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    db.take_over(&admin, pages.private.list, &why()?).await?;
    let seen = sees(&test_db, &db, &admin).await?;
    assert!(seen.contains(&"space Private full".to_owned()), "{seen:?}");
    assert!(seen.contains(&"Diary full".to_owned()), "{seen:?}");
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let others = sees(&test_db, &db, &owner).await?;
    assert!(
        !others
            .iter()
            .any(|line| line.contains("Diary") || line.contains("Private"))
    );
    test_db.close().await
}

/// Somebody whose rank was too low for a while: they have the access again that they had.
#[tokio::test]
async fn a_guest_who_becomes_a_member_again_has_their_pages_back() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    db.change_role(&owner, world.a.member.id, WorkspaceRole::Guest)
        .await?;
    assert_eq!(orphans(&db, &owner, &pages).await?.len(), 2);
    db.change_role(&owner, world.a.member.id, WorkspaceRole::Member)
        .await?;
    assert_eq!(orphans(&db, &owner, &pages).await?, []);
    let taken = db.take_over(&owner, pages.restricted_list, &why()?).await;
    assert_eq!(code(taken), Some(ApiErrorCode::NotFound));
    test_db.close().await
}

/// The second one comes too late, and an admin who is one no more does as well.
#[tokio::test]
async fn one_admin_takes_it_over_and_only_an_admin() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = left_behind(&test_db, &world, &db).await?;
    let (admin, owner) = (&world.a.admin, &world.a.owner);
    let mut both = JoinSet::new();
    for actor in [admin, owner] {
        let (db, by, reason) = (db.clone(), scope(&db, actor, world.a.id).await?, why()?);
        both.spawn(async move { code(db.take_over(&by, pages.restricted_list, &reason).await) });
    }
    let mut outcomes = Vec::new();
    while let Some(done) = both.join_next().await {
        outcomes.push(done?);
    }
    outcomes.sort_by_key(Option::is_some);
    assert_eq!(outcomes, [None, Some(ApiErrorCode::NotFound)]);

    let was_admin = scope(&db, admin, world.a.id).await?;
    run(
        test_db.pool(),
        "UPDATE memberships SET role = 'member' WHERE user_id = $1",
        admin,
    )
    .await?;
    let taken = db.take_over(&was_admin, pages.private.list, &why()?).await;
    assert_eq!(code(taken), Some(ApiErrorCode::Forbidden));
    test_db.close().await
}
