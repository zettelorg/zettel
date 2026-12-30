//! A notification goes with what it is about, and `zettel verify` finds one that points at nothing.

use anyhow::{Context as _, Result};
use zettel_api::WorkspaceSlug;
use zettel_db::Walk;
use zettel_db::comments::{CommentDamage, DamagedComment, InspectedComments};

use super::{hear, ids, mentioning, stored, thread_for, told_of};
use crate::support::session;
use crate::tree::support::{Stage, announced};

/// Everything that is stored of notifications, in parts of two.
async fn looked(stage: &Stage) -> Result<InspectedComments> {
    let mut found = InspectedComments::default();
    let mut way = Walk::through_all();
    while let Some(part) = stage.db.inspect_notifications(&mut way, 2).await? {
        found.looked_at += part.looked_at;
        found.damaged.extend(part.damaged);
    }
    Ok(found)
}

/// **A notification never points at nothing.** A comment that is deleted takes those about it, and a thread
/// those about all of its comments, and whoever had one and can open the page hears that their inbox has
/// changed. Somebody who cannot open it any more hears nothing: for them nothing was there.
#[tokio::test]
async fn a_comment_and_a_thread_take_their_notifications_with_them() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, page) = (&stage.db, &stage.world.a, stage.pages.extended);
    let (owner, member, guest) = (a.owner.id, a.member.id, a.guest.id);
    let new = thread_for("Who comes? ", &[member, guest])?;
    let thread = db.create_thread(&stage.admin, page, &new).await?;
    let at = (page, thread.id);
    let says = mentioning("I do. ", &[owner]);
    let answer = db.add_comment(&stage.member, at, &says?).await?.id;
    let says = mentioning("I too. ", &[]);
    db.add_comment(&stage.guest, at, &says?).await?;
    // Of the thread: the owner, the member, the guest. Of the first answer: the admin and the owner. Of the
    // second: the admin and the member.
    assert_eq!(stored(&stage).await?, 7);
    assert_eq!(looked(&stage).await?.looked_at, 7);
    let mut signals = db.signals();

    let _ = db
        .delete_comment(&stage.member, (page, thread.id, answer))
        .await?;
    assert_eq!(told_of(&stage, answer).await?.len(), 0);
    assert_eq!(stored(&stage).await?, 5);
    let heard = announced(&mut signals)?;
    assert!(heard.contains(&hear(vec![a.admin.id, owner])), "{heard:?}");

    // The guest loses the page, and then the thread goes.
    let none = zettel_api::SetGrant {
        grantee: zettel_api::Grantee::User { user_id: guest },
        change: zettel_api::GrantChange::Remove,
    };
    db.set_page_grant(&stage.owner, page, none).await?;
    announced(&mut signals)?;
    let _ = db.delete_thread(&stage.owner, at).await?;
    assert_eq!(stored(&stage).await?, 0);
    let heard = announced(&mut signals)?;
    let people = vec![a.admin.id, owner, member];
    assert!(heard.contains(&hear(people)), "{heard:?}");
    assert_eq!(looked(&stage).await?, InspectedComments::default());
    stage.close().await
}

/// A page that is deleted for good, a person who leaves and a workspace that is removed leave no row.
#[tokio::test]
async fn a_page_a_person_and_a_workspace_take_theirs() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, pages) = (&stage.db, &stage.world.a, &stage.pages);
    let people = [a.owner.id, a.member.id];
    for page in [pages.root, pages.child, pages.extended] {
        let new = thread_for("Look: ", &people)?;
        db.create_thread(&stage.admin, page, &new).await?;
    }
    assert_eq!(stored(&stage).await?, 6);
    db.trash_page(&stage.owner, pages.extended).await?;
    db.delete_page(&stage.owner, pages.extended).await?;
    assert_eq!(stored(&stage).await?, 4);
    db.remove_member(&stage.member, a.member.id).await?;
    assert_eq!(stored(&stage).await?, 2);
    assert_eq!(ids(&stage, &stage.owner).await?.len(), 2);
    assert_eq!(looked(&stage).await?.damaged, vec![]);

    let slug = WorkspaceSlug::try_from(a.slug.clone())?;
    let person = session(db, &a.owner).await?.context("not signed in")?;
    assert_eq!(db.unread_everywhere(&person).await?.len(), 1);
    db.delete_workspace(&stage.owner, &slug).await?;
    // It is gone for everybody at once, before its rows are.
    assert_eq!(db.unread_everywhere(&person).await?, []);
    db.remove_deleted().await?;
    assert_eq!(stored(&stage).await?, 0);
    stage.close().await
}

/// What no function leaves behind and no constraint stops: a notification that names a comment and a page
/// on which that comment is not.
#[tokio::test]
async fn verify_finds_a_notification_that_names_a_comment_where_it_is_not() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, pages) = (&stage.db, &stage.world.a, &stage.pages);
    let new = thread_for("Look: ", &[a.member.id])?;
    let thread = db.create_thread(&stage.admin, pages.child, &new).await?;
    assert_eq!(looked(&stage).await?.damaged, vec![]);
    let moved = "UPDATE notifications SET page_id = $1::uuid WHERE user_id = $2::uuid";
    let values = [pages.root.0.to_string(), a.member.id.0.to_string()];
    stage.test_db.run(moved, &[&values[0], &values[1]]).await?;
    let found = looked(&stage).await?;
    let damaged = DamagedComment {
        page: pages.root,
        thread: thread.id,
        comment: Some(thread.first.id),
        damage: CommentDamage::Told,
    };
    assert_eq!((found.looked_at, found.damaged), (2, vec![damaged]));
    // Its person does not see it: a comment is read on its page.
    assert_eq!(ids(&stage, &stage.member).await?, []);
    stage.close().await
}
