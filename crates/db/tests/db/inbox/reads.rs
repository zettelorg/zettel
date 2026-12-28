//! What an inbox shows, and that each workspace has its own.

use anyhow::{Context as _, Result};
use zettel_api::{NotificationAbout, NotificationState, Unread, UnreadWorkspace};
use zettel_test_support::fixtures::PageWorld;

use super::{inbox, mentioning, thread_for};
use crate::support::{scope, session};
use crate::tree::support::Stage;

/// A notification shows the comment as its thread shows it to the same reader at that moment: the words of
/// now, and the names that this reader may know. Nothing of that is stored with it.
#[tokio::test]
async fn a_notification_shows_its_comment_as_the_thread_does_now() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, page) = (&stage.db, &stage.world.a, stage.pages.extended);
    let people = [a.owner.id, a.member.id, a.guest.id];
    let new = thread_for("Cabin: ", &people)?;
    let thread = db.create_thread(&stage.admin, page, &new).await?;
    let at = (page, thread.id);
    let says = mentioning("Or the hut: ", &people)?;
    db.change_comment(&stage.admin, (page, thread.id, thread.first.id), &says)
        .await?;
    let renamed = "UPDATE pages SET title = 'Winter' WHERE id = $1::uuid";
    stage.test_db.run(renamed, &[&page.0.to_string()]).await?;

    for reader in [&stage.owner, &stage.member, &stage.guest] {
        let list = db.notifications(reader, None, None).await?;
        let whole = db.thread(reader, at, None).await?;
        let [told] = &list.notifications[..] else {
            anyhow::bail!("{list:?}");
        };
        assert_eq!(told.page.title.as_str(), "Winter");
        assert_eq!(told.state, NotificationState::Unread);
        let NotificationAbout::CommentMention { thread_id, comment } = &told.about else {
            anyhow::bail!("{told:?}");
        };
        assert_eq!((*thread_id, comment), (thread.id, &whole.comments[0]));
        assert!(comment.edited_at.is_some());
        assert_eq!(list.named, whole.named, "who is named, and how");
        assert_eq!(list.next, None);
    }
    stage.close().await
}

/// Somebody in two workspaces has two inboxes and two counts. A notification of one is not in the other,
/// cannot be marked from there, and the workspaces with something unread are named each with its own count.
#[tokio::test]
async fn each_workspace_has_its_own_inbox() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, world) = (&stage.db, &stage.world);
    let (a, b, both) = (&world.a, &world.b, &world.both);
    let elsewhere = PageWorld::create(&stage.test_db, b).await?;
    let in_a = scope(db, both, a.id).await?;
    let in_b = scope(db, both, b.id).await?;
    let member_of_b = scope(db, &b.member, b.id).await?;

    for _ in 0..2 {
        let new = thread_for("Here: ", &[both.id])?;
        db.create_thread(&stage.member, stage.pages.root, &new)
            .await?;
    }
    let new = thread_for("There: ", &[both.id])?;
    db.create_thread(&member_of_b, elsewhere.root, &new).await?;

    let here = inbox(&stage, &in_a).await?;
    let there = inbox(&stage, &in_b).await?;
    let pages = |all: &[zettel_api::Notification]| -> Vec<_> {
        all.iter().map(|told| told.page.page_id).collect()
    };
    assert_eq!(pages(&here), [stage.pages.root; 2]);
    assert_eq!(pages(&there), [elsewhere.root]);

    let person = session(db, both).await?.context("not signed in")?;
    let unread = |workspace_id, unread| UnreadWorkspace {
        workspace_id,
        unread: Unread::Exactly { unread },
    };
    let mut expected = vec![unread(a.id, 2), unread(b.id, 1)];
    expected.sort_by_key(|workspace| workspace.workspace_id);
    assert_eq!(db.unread_everywhere(&person).await?, expected);

    // The newest of the other workspace is no notification here: not to mark, and not as the one up to which
    // everything is read.
    let read = NotificationState::Read;
    let not_there = Some(zettel_api::ApiErrorCode::NotFound);
    let wrong = db.set_notification_state(&in_a, there[0].id, read).await;
    assert_eq!(crate::support::refused_as(wrong), not_there);
    let wrong = db.set_notifications_read(&in_a, there[0].id).await;
    assert_eq!(crate::support::refused_as(wrong), not_there);
    let left = db.set_notifications_read(&in_a, here[0].id).await?;
    assert_eq!(left, Unread::Exactly { unread: 0 });
    assert_eq!(db.unread(&in_b).await?, Unread::Exactly { unread: 1 });
    assert_eq!(db.unread_everywhere(&person).await?, [unread(b.id, 1)]);
    stage.close().await
}
