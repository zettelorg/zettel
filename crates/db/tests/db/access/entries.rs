//! What the share dialog of a page is told: who has access, why, and nothing about what is hidden.

use anyhow::{Context as _, Result};
use zettel_api::{
    AccessLevel, AccessSource, ApiErrorCode, Grantee, PageId, PageSharing, ParentRef, SharingMode,
};
use zettel_db::{Db, Scope};
use zettel_test_support::fixtures::{PageWorld, Tree};

use super::{person, set};
use crate::support::{scope, world};
use crate::tenancy::code;

async fn sharing(db: &Db, reader: &Scope, page: PageId) -> Result<PageSharing> {
    let access = db.page_access(reader, page, AccessLevel::View).await?;
    Ok(db.page_sharing(&access).await?)
}

/// `name level from … direct` for each line.
fn lines(sharing: &PageSharing) -> Vec<String> {
    let line = |entry: &zettel_api::AccessEntry| {
        let from = match &entry.source {
            AccessSource::Here => "here".to_owned(),
            AccessSource::Page { title, .. } => format!("page {}", title.as_str()),
            AccessSource::HiddenPage => "a hidden page".to_owned(),
            AccessSource::Space { name, .. } => format!("space {}", name.as_str()),
            AccessSource::HiddenSpace => "a hidden space".to_owned(),
            AccessSource::Group { name, .. } => format!("the group {}", name.as_str()),
            AccessSource::Everyone => "everyone".to_owned(),
        };
        let direct = entry.direct.as_ref();
        let direct = direct.map_or("nothing", |direct| super::word(direct.level));
        format!(
            "{} {} from {from}, {direct} here",
            entry.name,
            super::word(entry.level)
        )
    };
    sharing.entries.iter().map(line).collect()
}

#[tokio::test]
async fn everybody_who_has_access_is_there_once_with_the_highest_level_and_where_it_is_from()
-> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let a = &world.a;
    let tree = Tree::new(&test_db, a);
    let owner = scope(&db, &a.owner, a.id).await?;
    let inherited = sharing(&db, &owner, pages.child).await?;
    assert_eq!(inherited.mode, SharingMode::Inherited);
    let above = [
        "owner-a full from space General, nothing here",
        "Workspace a edit from space General, nothing here",
    ];
    assert_eq!(lines(&inherited), above);
    let space = AccessSource::Space {
        space_id: pages.team.id,
        name: "General".to_owned().try_into()?,
    };
    assert_eq!(inherited.entries[0].source, space);

    let crew = a.group_of(&test_db, "Crew", &[&a.guest]).await?;
    let crew = Grantee::Group { group_id: crew };
    for (who, level) in [
        (crew, AccessLevel::Comment),
        // Less than from above, and exactly as much.
        (person(&a.owner), AccessLevel::View),
        (Grantee::Everyone, AccessLevel::Edit),
        (person(&a.member), AccessLevel::Full),
    ] {
        tree.grant(pages.extended_list, who, level).await?;
    }
    let below = ParentRef::Page {
        page_id: pages.extended,
    };
    let page = tree.page(below, "Below").await?;
    let own = tree.extend(page).await?;
    tree.grant(own, crew, AccessLevel::Edit).await?;
    tree.grant(own, person(&a.member), AccessLevel::Edit)
        .await?;
    let extended = sharing(&db, &owner, page).await?;
    assert_eq!(extended.mode, SharingMode::Extended);
    assert_eq!(
        lines(&extended),
        [
            "member-a full from page Notes for Gus, edit here",
            "owner-a full from space General, nothing here",
            // As much from the page as from the space: the nearer one counts.
            "Workspace a edit from page Notes for Gus, nothing here",
            "Crew edit from here, edit here",
            "guest-a edit from the group Crew, nothing here",
        ]
    );
    let level = db
        .page_access(&owner, page, AccessLevel::View)
        .await?
        .level();
    assert_eq!(level, AccessLevel::Full, "as the dialog says");

    let member = scope(&db, &a.member, a.id).await?;
    let restricted = sharing(&db, &member, pages.restricted).await?;
    assert_eq!(restricted.mode, SharingMode::Restricted);
    assert_eq!(lines(&restricted), ["member-a full from here, full here"]);
    test_db.close().await
}

/// The title of a page above is as secret as the page.
#[tokio::test]
async fn what_the_reader_cannot_open_is_not_named_anywhere() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let a = &world.a;
    let tree = Tree::new(&test_db, a);
    // In `Board`, which is the admin's: `Minutes` adds the member, and `Bonus` is between the two.
    let bonus = tree.page(pages.closed.top(), "Bonus").await?;
    let bonus_list = tree.extend(bonus).await?;
    tree.grant(bonus_list, person(&a.owner), AccessLevel::Comment)
        .await?;
    let page = tree
        .page(ParentRef::Page { page_id: bonus }, "Shared")
        .await?;
    let own = tree.extend(page).await?;
    tree.grant(own, person(&a.member), AccessLevel::Edit)
        .await?;

    let member = scope(&db, &a.member, a.id).await?;
    let seen = sharing(&db, &member, page).await?;
    assert_eq!(
        lines(&seen),
        [
            "admin-a full from a hidden space, nothing here",
            "member-a edit from here, edit here",
            "owner-a comment from a hidden page, nothing here",
        ]
    );
    // As JSON it is looked at in `tests/http/sharing`.
    let answer = format!("{seen:?}");
    for hidden in [
        "Bonus".to_owned(),
        "Board".to_owned(),
        bonus.0.to_string(),
        pages.closed.id.0.to_string(),
        pages.closed.list.0.to_string(),
        bonus_list.0.to_string(),
    ] {
        assert!(!answer.contains(&hidden), "{hidden} is in {answer}");
    }

    // The owner can open `Bonus` and not the space, and the admin both.
    let owner = scope(&db, &a.owner, a.id).await?;
    let from = |sharing: &PageSharing| -> Vec<String> {
        let all = lines(sharing).into_iter();
        all.filter_map(|line| Some(line.split_once(" from ")?.1.split_once(',')?.0.to_owned()))
            .collect()
    };
    let seen = sharing(&db, &owner, page).await?;
    assert_eq!(from(&seen), ["a hidden space", "here", "page Bonus"]);
    let admin = scope(&db, &a.admin, a.id).await?;
    let seen = sharing(&db, &admin, page).await?;
    assert_eq!(from(&seen), ["space Board", "here", "page Bonus"]);

    // They lose sight of it, and the dialog with it.
    db.set_page_grant(&admin, bonus, super::remove(person(&a.owner)))
        .await?;
    assert!(sharing(&db, &owner, page).await.is_err());
    db.set_page_grant(&admin, page, set(person(&a.owner), AccessLevel::View))
        .await?;
    let seen = sharing(&db, &owner, page).await?;
    assert_eq!(from(&seen), ["a hidden space", "here", "here"]);
    test_db.close().await
}

/// Somebody who had full access before they became a guest is still on the list with it.
#[tokio::test]
async fn a_guest_is_shown_with_what_they_can_do() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let tree = Tree::new(&test_db, &world.a);
    let guest = person(&world.a.guest);
    tree.grant(pages.restricted_list, guest, AccessLevel::Full)
        .await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let seen = sharing(&db, &member, pages.restricted).await?;
    assert_eq!(
        lines(&seen),
        [
            "member-a full from here, full here",
            "guest-a edit from here, edit here"
        ]
    );
    test_db.close().await
}

/// Access ended between finding the page and reading who has access.
#[tokio::test]
async fn somebody_who_has_just_lost_access_sees_nobody() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let access = db
        .page_access(&member, pages.shared, AccessLevel::View)
        .await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    db.set_page_grant(
        &admin,
        pages.shared,
        set(person(&world.a.guest), AccessLevel::View),
    )
    .await?;
    db.set_page_grant(&admin, pages.shared, super::remove(person(&world.a.member)))
        .await?;
    let gone = db.page_sharing(&access).await;
    assert_eq!(code(gone), Some(ApiErrorCode::NotFound));
    test_db.close().await
}

/// Less by name than through others: on the same list that is stored, and the line says what is so. What
/// comes from above is refused instead, see `grants.rs`.
#[tokio::test]
async fn a_lower_grant_does_not_look_as_if_it_counted() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let a = &world.a;
    let member = scope(&db, &a.member, a.id).await?;
    let admin = scope(&db, &a.admin, a.id).await?;
    let page = pages.restricted;
    let crew = a.group_of(&test_db, "Crew", &[&a.admin]).await?;
    let crew = Grantee::Group { group_id: crew };
    for (who, level) in [
        (Grantee::Everyone, AccessLevel::Comment),
        (crew, AccessLevel::Edit),
        (person(&a.admin), AccessLevel::View),
        (person(&a.owner), AccessLevel::View),
    ] {
        db.set_page_grant(&member, page, set(who, level)).await?;
    }
    let seen = sharing(&db, &member, page).await?;
    assert_eq!(
        lines(&seen),
        [
            "member-a full from here, full here",
            "Crew edit from here, edit here",
            "admin-a edit from the group Crew, view here",
            "Workspace a comment from here, comment here",
            "owner-a comment from everyone, view here",
        ]
    );
    let left = |name: &str| {
        let entry = seen.entries.iter().find(|entry| entry.name == name);
        entry.and_then(|entry| entry.direct.clone())
    };
    let admins = left("admin-a").context("no grant")?;
    let without = admins.without.context("they stay in")?;
    assert_eq!(without.level, AccessLevel::Edit);
    assert_eq!(admins.mine_without, Some(AccessLevel::Full));
    let mine = left("member-a").context("no grant")?;
    assert_eq!(mine.mine_without, Some(AccessLevel::Comment));

    // The admin reads the same lines, and what each means for them.
    let seen = sharing(&db, &admin, page).await?;
    assert_eq!(seen.mine.level, AccessLevel::Edit);
    assert!(matches!(seen.mine.source, AccessSource::Group { .. }));
    let group = seen.entries.iter().find(|entry| entry.grantee == crew);
    let group = group
        .and_then(|entry| entry.direct.as_ref())
        .context("no grant")?;
    assert_eq!(group.mine_without, Some(AccessLevel::Comment));
    test_db.close().await
}

#[tokio::test]
async fn a_group_of_guests_ends_at_edit_and_a_mixed_one_does_not() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let a = &world.a;
    let member = scope(&db, &a.member, a.id).await?;
    for (name, people) in [
        ("Guests", vec![&a.guest]),
        ("Mixed", vec![&a.guest, &a.owner]),
        ("Nobody", vec![]),
    ] {
        let group_id = a.group_of(&test_db, name, &people).await?;
        let full = set(Grantee::Group { group_id }, AccessLevel::Full);
        db.set_page_grant(&member, pages.restricted, full).await?;
    }
    let seen = sharing(&db, &member, pages.restricted).await?;
    let groups = seen.entries.iter().map(|entry| {
        let direct = entry.direct.as_ref().map(|direct| direct.level);
        (entry.name.as_str(), entry.level, entry.is_capped, direct)
    });
    let (full, given) = (AccessLevel::Full, Some(AccessLevel::Full));
    assert_eq!(
        groups.collect::<Vec<_>>(),
        [
            ("Mixed", full, false, given),
            ("Nobody", full, false, given),
            ("member-a", full, false, given),
            ("Guests", AccessLevel::Edit, true, given),
        ]
    );
    test_db.close().await
}
