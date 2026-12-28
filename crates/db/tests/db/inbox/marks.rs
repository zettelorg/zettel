//! Marking notifications as read, one or all up to one.

use std::num::NonZeroU32;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use zettel_api::{
    ApiErrorCode, NotificationId, NotificationState, RestrictKeep, TokenScope, Unread, UserId,
};
use zettel_db::approval::{Deed, InboxDeed};
use zettel_db::{Refusal, Scope};

use super::{hear, ids, inbox, is_silent, pages_told, stored, thread_for, told_by_many};
use crate::approver::Always;
use crate::support::refused_as;
use crate::tree::support::{Stage, announced, refusal};

const READ: NotificationState = NotificationState::Read;
const UNREAD: NotificationState = NotificationState::Unread;

fn exactly(unread: u32) -> Unread {
    Unread::counted(unread)
}

/// The admin begins a thread on each of these pages and mentions these people.
async fn tell(stage: &Stage, pages: &[zettel_api::PageId], people: &[UserId]) -> Result<()> {
    for page in pages {
        let new = thread_for("Look: ", people)?;
        stage.db.create_thread(&stage.admin, *page, &new).await?;
    }
    Ok(())
}

/// Which of an inbox are unread, newest first.
async fn unread(stage: &Stage, reader: &Scope) -> Result<Vec<NotificationId>> {
    let all = inbox(stage, reader).await?;
    let unread = all.iter().filter(|told| told.state == UNREAD);
    Ok(unread.map(|told| told.id).collect())
}

/// A notification is marked by its person, in the inbox that they see. Marking it twice changes nothing
/// the second time, and nobody hears of it. Somebody else's, and one about a page that the caller cannot
/// open now, are not there: the same answer as for one that never was.
#[tokio::test]
async fn one_marks_what_is_in_ones_own_inbox() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, pages) = (&stage.db, &stage.world.a, &stage.pages);
    let (owner, member) = (a.owner.id, a.member.id);
    tell(&stage, &[pages.child, pages.root], &[owner, member]).await?;
    let mine = ids(&stage, &stage.member).await?;
    let [about_root, about_child] = mine[..] else {
        anyhow::bail!("{mine:?}");
    };
    let theirs = ids(&stage, &stage.owner).await?;
    let mut signals = db.signals();

    let left = db.set_notification_state(&stage.member, about_root, READ);
    assert_eq!(left.await?, exactly(1));
    assert_eq!(announced(&mut signals)?, [hear(vec![member])]);
    assert_eq!(unread(&stage, &stage.member).await?, [about_child]);
    let again = db.set_notification_state(&stage.member, about_root, READ);
    assert_eq!(again.await?, exactly(1));
    assert!(is_silent(&mut signals), "nothing has changed");
    let back = db.set_notification_state(&stage.member, about_root, UNREAD);
    assert_eq!(back.await?, exactly(2));
    assert_eq!(
        unread(&stage, &stage.owner).await?,
        theirs,
        "theirs are theirs"
    );

    let not_there = Some(Refusal::NO_NOTIFICATION);
    for state in [READ, UNREAD] {
        let other = db.set_notification_state(&stage.member, theirs[0], state);
        assert_eq!(refusal(other.await), not_there);
        let none = db.set_notification_state(&stage.member, NotificationId::generate(), state);
        assert_eq!(refusal(none.await), not_there);
    }
    assert_eq!(unread(&stage, &stage.owner).await?, theirs);

    // The page is closed to the member: what they were told of it cannot be marked, by itself or as the one
    // up to which everything is read, or with the rest, and it is unread still when the page is open again.
    db.restrict_page(&stage.owner, pages.child, RestrictKeep::OnlyMe)
        .await?;
    let hidden = db.set_notification_state(&stage.member, about_child, READ);
    assert_eq!(refusal(hidden.await), not_there);
    let hidden = db.set_notifications_read(&stage.member, about_child);
    assert_eq!(refusal(hidden.await), not_there);
    let left = db.set_notifications_read(&stage.member, about_root);
    assert_eq!(left.await?, exactly(0));
    db.inherit_page_access(&stage.owner, pages.child).await?;
    assert_eq!(unread(&stage, &stage.member).await?, [about_child]);
    stage.close().await
}

/// **"All as read" is all up to one that the caller names.** What is written after that one stays unread,
/// also when it arrives between the look at the inbox and the mark, and whatever the clocks say: the ids of
/// a workspace's notifications are in the order in which they were written, even after one from the future.
#[tokio::test]
async fn reading_through_one_leaves_what_came_after_it() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, pages) = (&stage.db, &stage.world.a, &stage.pages);
    let member = a.member.id;
    tell(
        &stage,
        &[pages.root, pages.child, pages.extended],
        &[member],
    )
    .await?;
    let seen = ids(&stage, &stage.member).await?;
    // The owner made these pages, and has three as well.
    assert_eq!(unread(&stage, &stage.owner).await?.len(), 3);

    // It arrives while the member looks at the three.
    tell(&stage, &[pages.root], &[member]).await?;
    let mut signals = db.signals();
    let left = db.set_notifications_read(&stage.member, seen[0]).await?;
    assert_eq!(left, exactly(1));
    assert_eq!(announced(&mut signals)?, [hear(vec![member])]);
    let now = unread(&stage, &stage.member).await?;
    assert!(now.len() == 1 && now[0] > seen[0], "{now:?}");
    assert_eq!(
        unread(&stage, &stage.owner).await?.len(),
        4,
        "only one's own"
    );

    // Once more it changes nothing, and through an older one neither.
    for through in [seen[0], seen[2]] {
        let left = db.set_notifications_read(&stage.member, through).await?;
        assert_eq!(left, exactly(1));
        assert!(is_silent(&mut signals), "nothing has changed");
    }

    // Somebody else's is no place in one's own inbox.
    let theirs = ids(&stage, &stage.owner).await?[0];
    let wrong = db.set_notifications_read(&stage.member, theirs).await;
    assert_eq!(refusal(wrong), Some(Refusal::NO_NOTIFICATION));

    // The newest of the member's says that it was written tomorrow, as after a clock that was set back.
    let tomorrow = "UPDATE notifications SET id = uuidv7(interval '1 day')
                     WHERE id = (SELECT id FROM notifications WHERE user_id = $1::uuid ORDER BY id DESC LIMIT 1)
                    RETURNING id::text";
    let whose = member.0.to_string();
    let tomorrow = stage.test_db.texts(tomorrow, &[&whose]).await?;
    let tomorrow = tomorrow.into_iter().flatten().next();
    let tomorrow = NotificationId(tomorrow.context("no notification")?.parse()?);
    tell(&stage, &[pages.child, pages.child], &[member]).await?;
    let now = unread(&stage, &stage.member).await?;
    assert_eq!(now.len(), 3);
    assert!(now[2] == tomorrow && now[1] > tomorrow, "{now:?}");
    assert!(now[0] > now[1], "two in the same moment are two places");
    let left = db.set_notifications_read(&stage.member, tomorrow).await?;
    assert_eq!(left, exactly(2), "what was written after it is unread");
    stage.close().await
}

/// A program that only reads reads the inbox of its person and marks nothing. One for a single space sees
/// what was told of the pages there and nothing else, in the list and in the count, and marks nothing else.
#[tokio::test]
async fn a_program_reads_and_marks_as_far_as_it_reaches() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, pages) = (&stage.db, &stage.world.a, &stage.pages);
    // `shared` is in a space that the member cannot open, and they can open the page.
    tell(
        &stage,
        &[pages.root, pages.shared, pages.extended],
        &[a.member.id],
    )
    .await?;
    let all = [pages.extended, pages.shared, pages.root];
    assert_eq!(pages_told(&stage, &stage.member).await?, all);
    let newest = ids(&stage, &stage.member).await?[0];
    let about_shared = ids(&stage, &stage.member).await?[1];

    let reads = crate::comments::program(&stage, TokenScope::Read).await?;
    assert_eq!(pages_told(&stage, &reads).await?, all);
    let marked = db.set_notification_state(&reads, newest, READ).await;
    assert_eq!(refused_as(marked), Some(ApiErrorCode::Forbidden));
    let marked = db.set_notifications_read(&reads, newest).await;
    assert_eq!(refused_as(marked), Some(ApiErrorCode::Forbidden));

    let confined = stage.program_for(pages.team.id).await?;
    let in_team = [pages.extended, pages.root];
    assert_eq!(pages_told(&stage, &confined).await?, in_team);
    let outside = db.set_notification_state(&confined, about_shared, READ);
    assert_eq!(refusal(outside.await), Some(Refusal::NO_NOTIFICATION));
    let left = db.set_notifications_read(&confined, newest).await?;
    assert_eq!(left, exactly(0), "of what it sees");
    assert_eq!(unread(&stage, &stage.member).await?, [about_shared]);
    assert_eq!(stored(&stage).await?, 5);
    stage.close().await
}

/// Before a program marks anything, its person reads how many it is and that it is their own. Nothing of a
/// comment is in that. What changes nothing says so.
#[tokio::test]
async fn marking_says_how_many_and_nothing_of_what_they_say() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, pages) = (&stage.db, &stage.world.a, &stage.pages);
    tell(&stage, &[pages.root, pages.child], &[a.member.id]).await?;
    let mine = ids(&stage, &stage.member).await?;
    let approver: Arc<Always> = Always::new(false);
    let asking = stage.member.clone().asking(approver.clone());
    let not = Some(Refusal::NOT_APPROVED);

    let all = db.set_notifications_read(&asking, mine[0]).await;
    assert_eq!(refusal(all), not);
    let one = db.set_notification_state(&asking, mine[1], READ).await;
    assert_eq!(refusal(one), not);
    let asked = approver.asked();
    let read = |count: u32| {
        let count = NonZeroU32::new(count).context("nothing is no count")?;
        anyhow::Ok(Deed::Inbox(InboxDeed::MarkRead { count }))
    };
    assert_eq!(asked, [read(2)?, read(1)?]);
    assert_eq!(unread(&stage, &stage.member).await?, mine);

    db.set_notification_state(&stage.member, mine[1], READ)
        .await?;
    let back = db.set_notification_state(&asking, mine[1], UNREAD).await;
    assert_eq!(refusal(back), not);
    assert_eq!(
        approver.asked().pop(),
        Some(Deed::Inbox(InboxDeed::MarkUnread))
    );
    // It is read already, and unread already: that is what its person reads, and it is a change that was
    // asked for like any other.
    let nothing = Some(Deed::Inbox(InboxDeed::Nothing));
    for (id, to) in [(mine[1], READ), (mine[0], UNREAD)] {
        let same = db.set_notification_state(&asking, id, to).await;
        assert_eq!(refusal(same), not);
        assert_eq!(approver.asked().pop(), nothing);
    }
    db.set_notifications_read(&stage.member, mine[0]).await?;
    let all = db.set_notifications_read(&asking, mine[0]).await;
    assert_eq!(refusal(all), not);
    assert_eq!(approver.asked().pop(), nothing);
    assert_eq!(approver.asked().len(), 6);
    stage.close().await
}

/// Nobody counts past 99, and the list goes on in parts of 50.
#[tokio::test]
async fn a_long_inbox_comes_in_parts_and_counts_to_more_than_99() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, pages) = (&stage.db, &stage.world.a, &stage.pages);
    // Of many writers: of one, an inbox holds no more than 100.
    told_by_many(&stage, pages.root, a.member.id, 105).await?;
    let all = ids(&stage, &stage.member).await?;
    assert_eq!(all.len(), 105);
    assert_eq!(
        db.unread(&stage.member).await?,
        Unread::counted(Unread::LOOKED_FOR)
    );
    let first = db.notifications(&stage.member, None, None).await?;
    assert_eq!((first.notifications.len(), first.next), (50, Some(all[49])));
    let left = db.set_notifications_read(&stage.member, all[5]).await?;
    assert_eq!(left, exactly(5));
    let left = db.set_notification_state(&stage.member, all[104], UNREAD);
    assert_eq!(left.await?, exactly(6));
    stage.close().await
}
