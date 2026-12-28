//! What an inbox shows of a page that its person cannot open any more.
//!
//! **A notification stays where it is when access ends, and is neither shown nor counted. It is there again
//! if access comes back, and goes with its comment, its page or its person.** Every test here reads the
//! inbox with `inbox`, which fails if the count is not of the list.

use anyhow::Result;
use zettel_api::{
    AccessChangeConsent, AccessLevel, GrantChange, Grantee, MovePage, PageId, PageOrder,
    PublicLinksSwitch, RestorePage, RestrictKeep, SetGrant, WorkspaceRole,
};
use zettel_test_support::fixtures::Tree;

use super::{pages_told, stored, thread_for};
use crate::support::{refused_as, scope, session};
use crate::tree::support::Stage;

/// The admin begins a thread on `root`, on `child` and on `extended`, and mentions the owner, the member and
/// the guest in each. The guest reads `extended` alone.
async fn told() -> Result<(Stage, [PageId; 3])> {
    let stage = Stage::new().await?;
    let (a, pages) = (&stage.world.a, &stage.pages);
    let people = [a.owner.id, a.member.id, a.guest.id];
    let on = [pages.root, pages.child, pages.extended];
    for page in on {
        let new = thread_for("Look: ", &people)?;
        stage.db.create_thread(&stage.admin, page, &new).await?;
    }
    let newest_first = [pages.extended, pages.child, pages.root];
    assert_eq!(pages_told(&stage, &stage.owner).await?, newest_first);
    assert_eq!(pages_told(&stage, &stage.member).await?, newest_first);
    assert_eq!(pages_told(&stage, &stage.guest).await?, [pages.extended]);
    assert_eq!(pages_told(&stage, &stage.admin).await?, []);
    assert_eq!(stored(&stage).await?, 7);
    Ok((stage, newest_first))
}

fn grant(grantee: Grantee, level: Option<AccessLevel>) -> SetGrant {
    let change = match level {
        Some(level) => GrantChange::Set { level },
        None => GrantChange::Remove,
    };
    SetGrant { grantee, change }
}

#[tokio::test]
async fn a_page_that_is_restricted_is_not_in_the_inbox_until_it_is_open_again() -> Result<()> {
    let (stage, all) = told().await?;
    let (db, pages) = (&stage.db, &stage.pages);
    let [extended, child, root] = all;
    db.restrict_page(&stage.owner, child, RestrictKeep::OnlyMe)
        .await?;
    assert_eq!(pages_told(&stage, &stage.member).await?, [extended, root]);
    assert_eq!(pages_told(&stage, &stage.owner).await?, all);
    assert_eq!(stored(&stage).await?, 7, "the row stays");

    // By a group that they are in, and out of it again.
    let friends = Grantee::Group {
        group_id: stage.world.a.group,
    };
    let member = stage.world.a.member.id;
    db.set_page_grant(&stage.owner, child, grant(friends, Some(AccessLevel::View)))
        .await?;
    assert_eq!(pages_told(&stage, &stage.member).await?, all);
    db.remove_group_member(&stage.owner, stage.world.a.group, member)
        .await?;
    assert_eq!(pages_told(&stage, &stage.member).await?, [extended, root]);

    db.inherit_page_access(&stage.owner, child).await?;
    assert_eq!(pages_told(&stage, &stage.member).await?, all);
    assert_eq!(pages_told(&stage, &stage.guest).await?, [pages.extended]);
    stage.close().await
}

#[tokio::test]
async fn a_page_that_moves_into_a_private_space_is_not_in_the_inbox_of_the_others() -> Result<()> {
    let (stage, all) = told().await?;
    let (db, a) = (&stage.db, &stage.world.a);
    let [extended, child, root] = all;
    let own = Tree::new(&stage.test_db, a).private_space(&a.owner).await?;
    let to = MovePage {
        parent: own.top(),
        order: PageOrder::Last,
        access_change: AccessChangeConsent::Accept,
    };
    db.move_page(&stage.owner, child, &to).await?;
    assert_eq!(pages_told(&stage, &stage.member).await?, [extended, root]);
    assert_eq!(pages_told(&stage, &stage.owner).await?, all);

    // With everything below it: `extended` is below `root`.
    db.move_page(&stage.owner, root, &to).await?;
    assert_eq!(pages_told(&stage, &stage.member).await?, []);
    // The guest is on the list of `extended` by name, which goes where the page goes.
    assert_eq!(pages_told(&stage, &stage.guest).await?, [extended]);
    assert_eq!(pages_told(&stage, &stage.owner).await?, all);
    assert_eq!(stored(&stage).await?, 7);
    stage.close().await
}

#[tokio::test]
async fn a_page_in_the_trash_is_not_in_the_inbox_and_one_deleted_for_good_has_no_row() -> Result<()>
{
    let (stage, all) = told().await?;
    let db = &stage.db;
    let [extended, child, root] = all;
    db.trash_page(&stage.member, extended).await?;
    for reader in [&stage.owner, &stage.member] {
        assert_eq!(pages_told(&stage, reader).await?, [child, root]);
    }
    assert_eq!(pages_told(&stage, &stage.guest).await?, []);
    assert_eq!(stored(&stage).await?, 7);

    db.restore_page(&stage.owner, extended, &RestorePage::Original)
        .await?;
    assert_eq!(pages_told(&stage, &stage.member).await?, all);
    assert_eq!(pages_told(&stage, &stage.guest).await?, [extended]);

    db.trash_page(&stage.owner, extended).await?;
    db.delete_page(&stage.owner, extended).await?;
    assert_eq!(pages_told(&stage, &stage.member).await?, [child, root]);
    assert_eq!(pages_told(&stage, &stage.guest).await?, []);
    assert_eq!(stored(&stage).await?, 4, "a page takes its rows with it");
    stage.close().await
}

#[tokio::test]
async fn whoever_becomes_a_guest_or_leaves_has_nothing_of_the_pages_they_lost() -> Result<()> {
    let (stage, all) = told().await?;
    let (db, a) = (&stage.db, &stage.world.a);
    let member = a.member.id;
    db.change_role(&stage.owner, member, WorkspaceRole::Guest)
        .await?;
    let as_guest = scope(db, &a.member, a.id).await?;
    assert_eq!(pages_told(&stage, &as_guest).await?, []);
    // Who they were when they asked does not count: what they are now does.
    assert_eq!(pages_told(&stage, &stage.member).await?, []);
    let person = session(db, &a.member).await?;
    let person = person.ok_or_else(|| anyhow::anyhow!("not signed in"))?;
    assert_eq!(db.unread_everywhere(&person).await?, []);

    db.change_role(&stage.owner, member, WorkspaceRole::Member)
        .await?;
    assert_eq!(pages_told(&stage, &stage.member).await?, all);
    assert_eq!(db.unread_everywhere(&person).await?.len(), 1);

    db.remove_member(&stage.owner, member).await?;
    assert_eq!(stored(&stage).await?, 4, "their rows go with them");
    assert_eq!(db.unread_everywhere(&person).await?, []);
    let listed = db.notifications(&stage.member, None, None).await;
    let counted = db.unread(&stage.member).await;
    match (listed, counted) {
        (Ok(listed), Ok(counted)) => {
            assert!(listed.notifications.is_empty() && counted.is_nothing());
        }
        (listed, counted) => {
            let code = Some(zettel_api::ApiErrorCode::NotFound);
            assert_eq!((refused_as(listed), refused_as(counted)), (code, code));
        }
    }
    assert_eq!(pages_told(&stage, &stage.owner).await?, all);
    stage.close().await
}

#[tokio::test]
async fn a_grant_that_is_taken_away_takes_the_page_out_of_the_inbox() -> Result<()> {
    let (stage, all) = told().await?;
    let (db, a, pages) = (&stage.db, &stage.world.a, &stage.pages);
    let [extended, ..] = all;
    let guest = Grantee::User {
        user_id: a.guest.id,
    };
    db.set_page_grant(&stage.owner, extended, grant(guest, None))
        .await?;
    assert_eq!(pages_told(&stage, &stage.guest).await?, []);
    db.set_page_grant(
        &stage.owner,
        extended,
        grant(guest, Some(AccessLevel::View)),
    )
    .await?;
    assert_eq!(pages_told(&stage, &stage.guest).await?, [extended]);

    // The space lets every member in, until it does not: only who is on its list by name is left.
    let team = pages.team.id;
    db.set_space_grant(&stage.owner, team, grant(Grantee::Everyone, None))
        .await?;
    assert_eq!(pages_told(&stage, &stage.member).await?, []);
    assert_eq!(pages_told(&stage, &stage.owner).await?, all);
    assert_eq!(pages_told(&stage, &stage.guest).await?, [extended]);
    let edit = Some(AccessLevel::Edit);
    db.set_space_grant(&stage.owner, team, grant(Grantee::Everyone, edit))
        .await?;
    assert_eq!(pages_told(&stage, &stage.member).await?, all);
    assert_eq!(stored(&stage).await?, 7);
    stage.close().await
}

/// The switch of a workspace for public links ends what visitors read, and nothing of an inbox: no visitor
/// has one, and whoever was told reads the page as before.
#[tokio::test]
async fn the_switch_for_public_links_changes_no_inbox() -> Result<()> {
    let (stage, all) = told().await?;
    let [extended, ..] = all;
    for switch in [PublicLinksSwitch::Off, PublicLinksSwitch::On] {
        stage.db.set_public_links(&stage.owner, switch).await?;
        assert_eq!(pages_told(&stage, &stage.owner).await?, all);
        assert_eq!(pages_told(&stage, &stage.member).await?, all);
        assert_eq!(pages_told(&stage, &stage.guest).await?, [extended]);
    }
    assert_eq!(stored(&stage).await?, 7);
    stage.close().await
}
