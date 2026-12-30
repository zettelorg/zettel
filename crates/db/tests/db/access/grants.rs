//! Sharing a page, changing somebody's level, and taking them off.

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::{
    AccessLevel, ApiErrorCode, GivenLevel, Grantee, GroupId, PageId, ParentRef, SharingMode,
    TokenScope, UserId, WorkspaceRole,
};
use zettel_db::{Committed, Db, PageSet, Readers, Scope, WorkspaceSignal};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{PageWorld, Tree};

use super::{person, remove, sees, set, touches};
use crate::support::{handle, scope, token_scope, world};
use crate::tenancy::{announced, code, tenant_rows};

async fn mode(db: &Db, scope: &Scope, page: PageId) -> Result<SharingMode> {
    let access = db.page_access(scope, page, AccessLevel::View).await?;
    Ok(access.list().mode())
}

/// Who is on the lists of the workspace, and which list each page has.
async fn access_rows(test_db: &TestDb) -> Result<Vec<Option<String>>> {
    test_db
        .texts(
            "SELECT concat_ws(' ', access_list_id, user_id, group_id, level) FROM access_grants
             UNION ALL SELECT concat_ws(' ', id, page_id, inherits_from) FROM access_lists
             UNION ALL SELECT concat_ws(' ', id, access_list_id) FROM pages ORDER BY 1",
            &[],
        )
        .await
}

#[tokio::test]
async fn the_first_grant_gives_a_page_a_list_and_the_last_one_takes_it_away() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let guest = scope(&db, &world.a.guest, world.a.id).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let before = (
        access_rows(&test_db).await?,
        sees(&test_db, &db, &member).await?,
    );
    let who = person(&world.a.guest);
    let mut signals = db.signals();

    db.set_page_grant(&owner, pages.root, set(who, AccessLevel::View))
        .await?;
    assert_eq!(mode(&db, &owner, pages.root).await?, SharingMode::Extended);
    // `Budget` goes with it, `Salaries` stands alone, and where they had more they keep it.
    assert_eq!(
        sees(&test_db, &db, &guest).await?,
        ["Budget view", "Notes for Gus comment", "Plan view"]
    );
    assert_eq!(sees(&test_db, &db, &member).await?, before.1);
    let root = db
        .page_access(&owner, pages.root, AccessLevel::View)
        .await?;
    let own = root.list().effective();
    let told = announced(&mut signals);
    let [Committed::Workspace { id, signals: told }] = &told[..] else {
        anyhow::bail!("not one change: {told:?}");
    };
    assert_eq!(*id, world.a.id);
    let [
        WorkspaceSignal::Pages(PageSet::Changed {
            before: old,
            after,
            page_ids,
        }),
        WorkspaceSignal::AccessChanged(Readers::People(touched)),
    ] = &told[..]
    else {
        anyhow::bail!("{told:?}");
    };
    assert_eq!(touched[..], [world.a.guest.id]);
    assert_eq!((*old, *after), (pages.team.list, own));
    let mut page_ids = page_ids.clone();
    page_ids.sort();
    let mut moved = [pages.root, pages.child];
    moved.sort();
    assert_eq!(page_ids, moved);

    // Another level needs no other list.
    db.set_page_grant(&owner, pages.root, set(who, AccessLevel::Edit))
        .await?;
    let told = Committed::Workspace {
        id: world.a.id,
        signals: vec![touches(&[&world.a.guest])],
    };
    assert_eq!(announced(&mut signals), [told]);
    assert_eq!(
        sees(&test_db, &db, &guest).await?,
        ["Budget edit", "Notes for Gus edit", "Plan edit"]
    );

    let admin = person(&world.a.admin);
    db.set_page_grant(&owner, pages.root, set(admin, AccessLevel::Full))
        .await?;
    db.set_page_grant(&owner, pages.root, remove(who)).await?;
    assert_eq!(
        mode(&db, &owner, pages.root).await?,
        SharingMode::Extended,
        "one is left"
    );
    db.set_page_grant(&owner, pages.root, remove(admin)).await?;
    assert_eq!(mode(&db, &owner, pages.root).await?, SharingMode::Inherited);
    assert_eq!(
        access_rows(&test_db).await?,
        before.0,
        "as if nothing had been"
    );
    assert_eq!(
        sees(&test_db, &db, &guest).await?,
        ["Notes for Gus comment"]
    );
    test_db.close().await
}

#[tokio::test]
async fn taking_somebody_off_who_is_not_on_the_page_says_what_they_keep() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let before = access_rows(&test_db).await?;
    let (admin, guest) = (person(&world.a.admin), person(&world.a.guest));
    let wider = Some(ApiErrorCode::InheritedAccessIsWider);
    for (by, page, whom, expected) in [
        // They can open it through the space, and still could.
        (&owner, pages.root, admin, wider),
        (&owner, pages.extended, admin, wider),
        (&owner, pages.root, Grantee::Everyone, wider),
        // They have nothing, so that is what they have.
        (&owner, pages.root, guest, None),
        (&member, pages.restricted, admin, None),
    ] {
        let done = db.set_page_grant(by, page, remove(whom)).await;
        assert_eq!(code(done), expected, "{whom:?} on {page:?}");
        assert_eq!(access_rows(&test_db).await?, before);
    }
    // Whoever has a line there loses it, whatever they keep, and the answer says what that is.
    let raised = set(admin, AccessLevel::Full);
    db.set_page_grant(&owner, pages.root, raised).await?;
    let lowered = db.set_page_grant(&owner, pages.root, remove(admin)).await?;
    let now = lowered.now.context("nothing about it")?;
    let [change] = &now.readers.less.people[..] else {
        anyhow::bail!("{now:?}");
    };
    assert_eq!(
        (now.level, change.after),
        (GivenLevel::Edit, GivenLevel::Edit)
    );
    assert_eq!(access_rows(&test_db).await?, before);
    let again = db.set_page_grant(&owner, pages.root, remove(admin)).await;
    assert_eq!(code(again), wider);
    test_db.close().await
}

/// They would still be able to do more, and whoever shares the page would think that they cannot.
#[tokio::test]
async fn less_than_what_is_inherited_is_refused_and_not_pretended() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let a = &world.a;
    let owner = scope(&db, &a.owner, a.id).await?;
    let tree = Tree::new(&test_db, a);
    let crew = a.group_of(&test_db, "Crew", &[&a.guest, &a.admin]).await?;
    let guests = a.group_of(&test_db, "Guests", &[&a.guest]).await?;
    let (crew, guests) = (
        Grantee::Group { group_id: crew },
        Grantee::Group { group_id: guests },
    );
    tree.grant(pages.team.list, crew, AccessLevel::Comment)
        .await?;
    let wider = Some(ApiErrorCode::InheritedAccessIsWider);
    let (view, comment, edit, full) = (
        AccessLevel::View,
        AccessLevel::Comment,
        AccessLevel::Edit,
        AccessLevel::Full,
    );
    for (who, level, expected) in [
        // By a grant of their own, above.
        (person(&a.owner), edit, wider),
        // Through everyone.
        (person(&a.member), comment, wider),
        (person(&a.member), edit, None),
        (person(&a.member), full, None),
        // Through their group, because everyone is not for guests.
        (person(&a.guest), view, wider),
        (person(&a.guest), comment, None),
        // The admin in it may edit.
        (crew, comment, wider),
        (crew, edit, None),
        // Nobody in this one has anything from everyone.
        (guests, view, None),
        (Grantee::Everyone, comment, wider),
        (Grantee::Everyone, edit, None),
    ] {
        let page = tree.page(pages.team.top(), "page").await?;
        let before = access_rows(&test_db).await?;
        let shared = db.set_page_grant(&owner, page, set(who, level)).await;
        assert_eq!(code(shared), expected, "{who:?}, {level:?}");
        let changed = access_rows(&test_db).await? != before;
        assert_eq!(changed, expected.is_none(), "{who:?}, {level:?}");
    }
    // The same on a page that has a list already. What counts is above it, not what it adds.
    let own = set(person(&a.guest), edit);
    db.set_page_grant(&owner, pages.extended, own).await?;
    db.set_page_grant(&owner, pages.extended, set(person(&a.guest), comment))
        .await?;
    let refused = db
        .set_page_grant(&owner, pages.extended, set(person(&a.guest), view))
        .await;
    assert_eq!(code(refused), wider);
    // Where nothing is inherited, everybody can be given less.
    let member = scope(&db, &a.member, a.id).await?;
    db.set_page_grant(&member, pages.restricted, set(person(&a.owner), view))
        .await?;
    test_db.close().await
}

#[tokio::test]
async fn a_page_is_shared_with_people_and_groups_of_the_workspace_only() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let before = tenant_rows(&test_db, world.a.id).await?;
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
            let refused = db.set_page_grant(&owner, pages.root, wish).await;
            assert_eq!(code(refused), Some(ApiErrorCode::NotFound), "{wish:?}");
        }
    }
    let full = set(person(&world.a.guest), AccessLevel::Full);
    for page in [pages.root, pages.extended] {
        let refused = db.set_page_grant(&owner, page, full).await;
        assert_eq!(code(refused), Some(ApiErrorCode::Conflict));
    }
    assert_eq!(tenant_rows(&test_db, world.a.id).await?, before);
    test_db.close().await
}

/// What somebody is told who may not share a page depends on what they can see of it, and on nothing else.
#[tokio::test]
async fn sharing_takes_full_access_to_a_page_that_is_not_in_the_trash() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let b = PageWorld::create(&test_db, &world.b).await?;
    let before = tenant_rows(&test_db, world.a.id).await?;
    let (not_found, forbidden, trashed) = (
        Some(ApiErrorCode::NotFound),
        Some(ApiErrorCode::Forbidden),
        Some(ApiErrorCode::PageTrashed),
    );
    // Nobody there is in the workspace, which only somebody with full access is told.
    let wish = set(person(&world.outsider), AccessLevel::View);
    for (actor, page, expected) in [
        (&world.a.owner, pages.restricted, not_found),
        (&world.a.owner, pages.diary, not_found),
        (&world.a.admin, pages.orphaned, not_found),
        (&world.a.owner, b.root, not_found),
        (&world.a.owner, PageId::generate(), not_found),
        (&world.a.member, pages.root, forbidden),
        (&world.a.member, pages.trashed, forbidden),
        (&world.a.guest, pages.extended, forbidden),
        (&world.a.owner, pages.trashed, trashed),
        (&world.a.owner, pages.trashed_child, trashed),
    ] {
        let by = scope(&db, actor, world.a.id).await?;
        let refused = [
            code(db.set_page_grant(&by, page, wish).await),
            code(
                db.restrict_page(&by, page, zettel_api::RestrictKeep::OnlyMe)
                    .await,
            ),
            code(db.inherit_page_access(&by, page).await),
        ];
        assert_eq!(refused, [expected; 3], "{} {page:?}", actor.email);
    }
    assert_eq!(tenant_rows(&test_db, world.a.id).await?, before);
    let writes = token_scope(&test_db, &db, &world.a, &world.a.owner, TokenScope::Write).await?;
    let refused = db.set_page_grant(&writes, pages.root, wish).await;
    assert_eq!(code(refused), forbidden);
    test_db.close().await
}

#[tokio::test]
async fn somebody_always_has_full_access_to_a_page() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let me = person(&world.a.member);
    let last = Some(ApiErrorCode::LastFullAccess);
    let before = access_rows(&test_db).await?;
    for wish in [remove(me), set(me, AccessLevel::Edit)] {
        let refused = db.set_page_grant(&member, pages.restricted, wish).await;
        assert_eq!(code(refused), last);
    }
    assert_eq!(access_rows(&test_db).await?, before);

    // Below a page that nobody has full access to, what the page adds is all there is.
    let tree = Tree::new(&test_db, &world.a);
    tree.grant(pages.orphaned_list, Grantee::Everyone, AccessLevel::Edit)
        .await?;
    let below = ParentRef::Page {
        page_id: pages.orphaned,
    };
    let page = tree.page(below, "below").await?;
    let own = tree.extend(page).await?;
    tree.grant(own, me, AccessLevel::Full).await?;
    assert_eq!(
        code(db.set_page_grant(&member, page, remove(me)).await),
        last
    );
    assert_eq!(code(db.inherit_page_access(&member, page).await), last);

    // Somebody else may take it over, and then they may go.
    let owner = person(&world.a.owner);
    db.set_page_grant(&member, pages.restricted, set(owner, AccessLevel::Full))
        .await?;
    db.set_page_grant(&member, pages.restricted, remove(me))
        .await?;
    let seen = sees(&test_db, &db, &member).await?;
    assert!(
        !seen.iter().any(|line| line.starts_with("Salaries")),
        "{seen:?}"
    );
    test_db.close().await
}

/// With two handles, as two servers would have them, so that they really meet in the database.
#[tokio::test]
async fn two_people_who_remove_each_other_leave_one_with_full_access() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let (member, admin) = (&world.a.member, &world.a.admin);
    let full = set(person(admin), AccessLevel::Full);
    db.set_page_grant(
        &scope(&db, member, world.a.id).await?,
        pages.restricted,
        full,
    )
    .await?;
    let mut both = JoinSet::new();
    for (by, whom) in [(member, admin), (admin, member)] {
        let (db, whom) = (handle(&test_db), person(whom));
        let by = scope(&db, by, world.a.id).await?;
        both.spawn(
            async move { code(db.set_page_grant(&by, pages.restricted, remove(whom)).await) },
        );
    }
    let mut outcomes = Vec::new();
    while let Some(done) = both.join_next().await {
        outcomes.push(done?);
    }
    outcomes.sort_by_key(Option::is_some);
    // Whoever comes second cannot open the page any more, and is told no more than that.
    assert_eq!(outcomes, [None, Some(ApiErrorCode::NotFound)]);
    test_db.close().await
}

/// Before and after, for somebody in the group and somebody who joins it later.
#[tokio::test]
async fn a_page_shared_with_a_group_opens_for_who_is_in_it_now() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let a = &world.a;
    let group_id = a.group_of(&test_db, "Crew", &[&a.guest]).await?;
    let member = scope(&db, &a.member, a.id).await?;
    let owner = scope(&db, &a.owner, a.id).await?;
    let guest = scope(&db, &a.guest, a.id).await?;
    let admin = scope(&db, &a.admin, a.id).await?;
    let sees_it = async |who: &Scope| -> Result<bool> {
        let seen = sees(&test_db, &db, who).await?;
        Ok(seen.contains(&"Salaries comment".to_owned()))
    };
    let crew = set(Grantee::Group { group_id }, AccessLevel::Comment);
    let mut signals = db.signals();
    db.set_page_grant(&member, pages.restricted, crew).await?;
    let told = Committed::Workspace {
        id: a.id,
        signals: vec![touches(&[&a.guest])],
    };
    assert_eq!(announced(&mut signals), [told], "those who are in it");
    assert!(sees_it(&guest).await? && !sees_it(&admin).await?);
    db.add_group_member(&owner, group_id, a.admin.id).await?;
    db.remove_group_member(&owner, group_id, a.guest.id).await?;
    assert!(!sees_it(&guest).await? && sees_it(&admin).await?);
    db.delete_group(&owner, group_id).await?;
    assert!(!sees_it(&admin).await?);
    test_db.close().await
}

/// When somebody edited the text of a page is not when somebody shared it.
#[tokio::test]
async fn sharing_does_not_count_as_editing() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let edited = "SELECT id::text || updated_at::text FROM pages ORDER BY id";
    let before = test_db.texts(edited, &[]).await?;
    let guest = person(&world.a.guest);
    let new = super::new_space("Kitchen", None)?;
    db.create_space(&owner, &new).await?;
    db.edit_space(&owner, pages.team.id, &super::spaces::rename("Family")?)
        .await?;
    db.set_space_grant(&owner, pages.team.id, set(guest, AccessLevel::View))
        .await?;
    db.set_page_grant(&owner, pages.root, set(guest, AccessLevel::Edit))
        .await?;
    db.set_page_grant(&owner, pages.root, remove(guest)).await?;
    db.restrict_page(&owner, pages.root, zettel_api::RestrictKeep::CurrentPeople)
        .await?;
    db.restrict_page(&owner, pages.root, zettel_api::RestrictKeep::OnlyMe)
        .await?;
    db.inherit_page_access(&owner, pages.root).await?;
    assert_eq!(test_db.texts(edited, &[]).await?, before);
    test_db.close().await
}

/// An invite rests on the full access of whoever made it.
#[tokio::test]
async fn an_invite_ends_when_its_maker_loses_full_access() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let (member, admin) = (person(&world.a.member), person(&world.a.admin));
    let by_member = scope(&db, &world.a.member, world.a.id).await?;
    let by_admin = scope(&db, &world.a.admin, world.a.id).await?;
    let open = "SELECT id::text FROM invites WHERE page_id IS NOT NULL";
    db.set_page_grant(&by_member, pages.restricted, set(admin, AccessLevel::Full))
        .await?;
    assert_eq!(test_db.texts(open, &[]).await?.len(), 1);
    db.set_page_grant(&by_admin, pages.restricted, set(member, AccessLevel::Edit))
        .await?;
    assert_eq!(test_db.texts(open, &[]).await?.len(), 0);
    test_db.close().await
}

/// The caller becomes a guest while their request waits.
#[tokio::test]
async fn access_counts_as_it_is_when_the_page_is_shared() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let mut lock = test_db.pool().begin().await?;
    sqlx::query("SELECT 1 FROM workspaces WHERE id = $1 FOR NO KEY UPDATE")
        .bind(world.a.id.0)
        .execute(&mut *lock)
        .await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let mut waiting = JoinSet::new();
    let (page, wish) = (pages.root, set(person(&world.a.guest), AccessLevel::View));
    let sharing = db.clone();
    waiting.spawn(async move { code(sharing.set_page_grant(&owner, page, wish).await) });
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
