//! Groups of members.

use anyhow::Result;
use zettel_api::{ApiErrorCode, GroupId, GroupName, UserId};
use zettel_db::{Committed, WorkspaceSignal};

use super::{announced, code, log, people_changed};
use crate::support::{scope, world};

fn name(text: &str) -> Result<GroupName> {
    Ok(GroupName::try_from(text.to_owned())?)
}

#[tokio::test]
async fn groups_are_listed_by_name_with_their_members_but_not_to_guests() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let new = db.create_group(&admin, &name("children")?).await?;
    assert!(new.member_ids.is_empty());
    let mut both = [world.a.guest.id, world.a.member.id];
    for user in both {
        // The second time they are in it already, and the answer is the same.
        for _ in 0..2 {
            let group = db.add_group_member(&admin, new.id, user).await?;
            assert!(group.id == new.id && group.member_ids.contains(&user));
        }
    }
    both.sort_by_key(|user| user.0);

    let member = scope(&db, &world.a.member, world.a.id).await?;
    let listed = db.groups(&member).await?;
    let listed: Vec<_> = listed
        .iter()
        .map(|group| (group.id, group.name.as_str(), group.member_ids.as_slice()))
        .collect();
    let friends = (world.a.group, "Friends", &[world.a.member.id][..]);
    assert_eq!(listed, [(new.id, "children", &both[..]), friends]);
    let guest = scope(&db, &world.a.guest, world.a.id).await?;
    let refused = db.groups(&guest).await;
    assert_eq!(code(refused), Some(ApiErrorCode::Forbidden));
    test_db.close().await
}

#[tokio::test]
async fn names_are_unique_whatever_their_case() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let taken = Some(ApiErrorCode::Conflict);
    let again = db.create_group(&admin, &name("FRIENDS")?).await;
    assert_eq!(code(again), taken);
    let other = db.create_group(&admin, &name("Work")?).await?;
    let renamed = db.rename_group(&admin, other.id, &name("friends")?).await;
    assert_eq!(code(renamed), taken);
    // Its own name in another case is free.
    let own_name = name("friends")?;
    let own = db.rename_group(&admin, world.a.group, &own_name).await?;
    assert_eq!((own.id, own.name.as_str()), (world.a.group, "friends"));
    assert_eq!(own.member_ids, [world.a.member.id]);
    assert_eq!(
        log(&test_db, world.a.id).await?,
        ["group_created Work", "group_renamed friends"]
    );
    test_db.close().await
}

#[tokio::test]
async fn every_change_is_logged_and_announced_once_and_no_change_is_silent() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let (group, guest) = (world.a.group, world.a.guest.id);
    let mut signals = db.signals();
    let of = |person| [people_changed(world.a.id, person)];
    for _ in 0..2 {
        db.add_group_member(&admin, group, guest).await?;
    }
    assert_eq!(announced(&mut signals), of(guest), "added");
    for _ in 0..2 {
        db.remove_group_member(&admin, group, guest).await?;
    }
    assert_eq!(announced(&mut signals), of(guest), "removed");
    for _ in 0..2 {
        db.rename_group(&admin, group, &name("Family")?).await?;
    }
    let renamed = Committed::Workspace {
        id: world.a.id,
        signals: vec![WorkspaceSignal::MembersChanged],
    };
    assert_eq!(announced(&mut signals), [renamed], "access is as it was");
    db.delete_group(&admin, group).await?;
    assert_eq!(announced(&mut signals), of(world.a.member.id), "deleted");
    let gone = db.delete_group(&admin, group).await;
    assert_eq!(code(gone), Some(ApiErrorCode::NotFound));
    assert!(announced(&mut signals).is_empty());
    assert_eq!(
        log(&test_db, world.a.id).await?,
        [
            "group_member_added Friends",
            "group_member_removed Friends",
            "group_renamed Family",
            "group_deleted Family",
        ]
    );
    test_db.close().await
}

#[tokio::test]
async fn people_and_groups_of_another_workspace_do_not_exist() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    let not_found = Some(ApiErrorCode::NotFound);
    for stranger in [world.b.member.id, world.outsider.id, UserId::generate()] {
        let added = db.add_group_member(&admin, world.a.group, stranger).await;
        assert_eq!(code(added), not_found);
        let removed = db
            .remove_group_member(&admin, world.a.group, stranger)
            .await;
        assert_eq!(code(removed), not_found);
    }
    let member = world.a.member.id;
    for group in [world.b.group, GroupId::generate()] {
        let added = db.add_group_member(&admin, group, member).await;
        assert_eq!(code(added), not_found);
        let removed = db.remove_group_member(&admin, group, member).await;
        assert_eq!(code(removed), not_found);
        let renamed = db.rename_group(&admin, group, &name("Mine")?).await;
        assert_eq!(code(renamed), not_found);
        assert_eq!(code(db.delete_group(&admin, group).await), not_found);
    }
    assert!(log(&test_db, world.a.id).await?.is_empty());
    let theirs = scope(&db, &world.b.member, world.b.id).await?;
    let theirs = db.groups(&theirs).await?;
    assert_eq!(theirs[0].member_ids, [world.b.member.id]);
    test_db.close().await
}

#[tokio::test]
async fn only_admins_change_groups() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let member = scope(&db, &world.a.member, world.a.id).await?;
    let (group, user) = (world.a.group, world.a.guest.id);
    let mine = name("Mine")?;
    // For an unknown group too, so that they learn nothing.
    for group in [group, GroupId::generate()] {
        for refused in [
            code(db.create_group(&member, &mine).await),
            code(db.rename_group(&member, group, &mine).await),
            code(db.delete_group(&member, group).await),
            code(db.add_group_member(&member, group, user).await),
            code(db.remove_group_member(&member, group, user).await),
        ] {
            assert_eq!(refused, Some(ApiErrorCode::Forbidden));
        }
    }
    assert!(log(&test_db, world.a.id).await?.is_empty());
    test_db.close().await
}

#[tokio::test]
async fn a_workspace_has_at_most_200_groups() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let admin = scope(&db, &world.a.admin, world.a.id).await?;
    // With the one that is there, one is missing.
    sqlx::query(
        "INSERT INTO groups (workspace_id, id, name)
         SELECT $1, uuidv7(), 'Group ' || n FROM generate_series(1, 198) n",
    )
    .bind(world.a.id.0)
    .execute(test_db.pool())
    .await?;
    db.create_group(&admin, &name("The last")?).await?;
    let refused = db.create_group(&admin, &name("One more")?).await;
    let message = refused.as_ref().err().map(ToString::to_string);
    assert_eq!(
        message.as_deref(),
        Some("a workspace has at most 200 groups")
    );
    assert_eq!(code(refused), Some(ApiErrorCode::Conflict));
    // Those of another workspace do not count, and a deleted one makes room.
    let elsewhere = scope(&db, &world.b.admin, world.b.id).await?;
    db.create_group(&elsewhere, &name("One more")?).await?;
    db.delete_group(&admin, world.a.group).await?;
    db.create_group(&admin, &name("One more")?).await?;
    test_db.close().await
}
