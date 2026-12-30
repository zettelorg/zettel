//! What people were told of a comment, after its words changed.

use anyhow::{Context as _, Result};
use zettel_api::{AccessLevel, GrantChange, Grantee, NotificationState, SetGrant, Unread};
use zettel_db::Refusal;
use zettel_db::approval::{CommentDeed, Deed};

use super::{
    MENTION, ON_PAGE, REPLY, hear, ids, inbox, kinds, mentioning, stored, thread_for, told_of,
};
use crate::approver::Always;
use crate::tree::support::{Stage, announced, refusal};

const READ: NotificationState = NotificationState::Read;

/// **A mention that goes leaves what a comment without it would have left.** Whoever wrote in a thread is
/// told of an answer there, and whoever made a page of a new thread on it. A writer who mentions that person
/// and then takes the mention out has not taken that from them: the notification says from then on what the
/// comment still is to them, and is read or unread as it was.
#[tokio::test]
async fn a_mention_that_goes_leaves_what_a_comment_without_it_would_have_left() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, page) = (&stage.db, &stage.world.a, stage.pages.extended);
    let (owner, guest) = (a.owner.id, a.guest.id);

    // The guest begins a thread. The member answers and mentions the guest: one row, the mention.
    let new = thread_for("Who books?", &[])?;
    let thread = db.create_thread(&stage.guest, page, &new).await?;
    let at = (page, thread.id);
    let says = mentioning("I do. ", &[guest])?;
    let answer = db.add_comment(&stage.member, at, &says).await?.id;
    assert_eq!(told_of(&stage, answer).await?, kinds([(guest, MENTION)]));
    let mut signals = db.signals();

    // The mention goes. The guest wrote in the thread, and is told of the answer, as of one without a mention.
    let plain = mentioning("I do. ", &[])?;
    db.change_comment(&stage.member, (page, thread.id, answer), &plain)
        .await?;
    assert_eq!(told_of(&stage, answer).await?, kinds([(guest, REPLY)]));
    assert_eq!(db.unread(&stage.guest).await?, Unread::counted(1));
    let heard = announced(&mut signals)?;
    assert!(heard.contains(&hear(vec![guest])), "{heard:?}");
    let other = db.add_comment(&stage.member, at, &plain).await?.id;
    assert_eq!(told_of(&stage, other).await?, kinds([(guest, REPLY)]));

    // The same for whoever made the page, who has read that they were mentioned: that stays read.
    let new = thread_for("About your page. ", &[owner])?;
    let second = db.create_thread(&stage.member, page, &new).await?;
    let first = second.first.id;
    assert_eq!(told_of(&stage, first).await?, kinds([(owner, MENTION)]));
    let newest = ids(&stage, &stage.owner).await?[0];
    db.set_notification_state(&stage.owner, newest, READ)
        .await?;
    let plain = mentioning("About your page. ", &[])?;
    db.change_comment(&stage.member, (page, second.id, first), &plain)
        .await?;
    assert_eq!(told_of(&stage, first).await?, kinds([(owner, ON_PAGE)]));
    let theirs = inbox(&stage, &stage.owner).await?;
    assert_eq!((theirs[0].id, theirs[0].state), (newest, READ));
    stage.close().await
}

/// Whoever is mentioned no more, and whom the comment is for in no other way, loses the notification of it.
/// Nobody else does: not who is still mentioned, and not who made the page.
#[tokio::test]
async fn a_mention_that_goes_takes_the_notification_of_that_person_alone() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, page) = (&stage.db, &stage.world.a, stage.pages.extended);
    let (owner, admin, member) = (a.owner.id, a.admin.id, a.member.id);
    let new = thread_for("Who comes? ", &[admin, member])?;
    let thread = db.create_thread(&stage.guest, page, &new).await?;
    let first = thread.first.id;
    let told = kinds([(owner, ON_PAGE), (admin, MENTION), (member, MENTION)]);
    assert_eq!(told_of(&stage, first).await?, told);
    let mut signals = db.signals();

    let fewer = mentioning("Who comes? ", &[member])?;
    db.change_comment(&stage.guest, (page, thread.id, first), &fewer)
        .await?;
    let told = kinds([(owner, ON_PAGE), (member, MENTION)]);
    assert_eq!(told_of(&stage, first).await?, told);
    assert_eq!(stored(&stage).await?, 2);
    let heard = announced(&mut signals)?;
    assert!(heard.contains(&hear(vec![admin])), "{heard:?}");
    stage.close().await
}

/// **Who wrote before a comment is who wrote before it, and not who answered it.** The guest begins a thread
/// and the member answers. Then the guest mentions the member in the first comment, and takes the mention out
/// again. The member wrote in the thread, but after that comment: it was never an answer to them, so nothing
/// is left of what they were told of it.
#[tokio::test]
async fn a_mention_that_goes_from_an_older_comment_leaves_nothing_to_who_answered_it() -> Result<()>
{
    let stage = Stage::new().await?;
    let (db, a, page) = (&stage.db, &stage.world.a, stage.pages.extended);
    let (owner, member) = (a.owner.id, a.member.id);
    let new = thread_for("Who books? ", &[])?;
    let thread = db.create_thread(&stage.guest, page, &new).await?;
    let first = (page, thread.id, thread.first.id);
    let plain = mentioning("I do.", &[])?;
    db.add_comment(&stage.member, (page, thread.id), &plain)
        .await?;

    let with = mentioning("Who books? ", &[member])?;
    db.change_comment(&stage.guest, first, &with).await?;
    let told = kinds([(owner, ON_PAGE), (member, MENTION)]);
    assert_eq!(told_of(&stage, thread.first.id).await?, told);
    db.change_comment(&stage.guest, first, &new.text).await?;
    let told = kinds([(owner, ON_PAGE)]);
    assert_eq!(told_of(&stage, thread.first.id).await?, told);
    stage.close().await
}

/// **Only those hear that a notification changed or went who can read the page now.** The member mentions
/// the admin and the guest. The guest loses the page, and then the mentions go: both notifications go with
/// them, and the admin hears it. The guest hears nothing: for them nothing was there.
#[tokio::test]
async fn whoever_lost_the_page_hears_nothing_of_a_change_of_its_comment() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, page) = (&stage.db, &stage.world.a, stage.pages.extended);
    let (owner, admin, guest) = (a.owner.id, a.admin.id, a.guest.id);
    let new = thread_for("Who comes? ", &[admin, guest])?;
    let thread = db.create_thread(&stage.member, page, &new).await?;
    let first = thread.first.id;
    let told = kinds([(owner, ON_PAGE), (admin, MENTION), (guest, MENTION)]);
    assert_eq!(told_of(&stage, first).await?, told);
    let none = SetGrant {
        grantee: Grantee::User { user_id: guest },
        change: GrantChange::Remove,
    };
    db.set_page_grant(&stage.owner, page, none).await?;
    let mut signals = db.signals();

    let plain = mentioning("Who comes? ", &[])?;
    db.change_comment(&stage.member, (page, thread.id, first), &plain)
        .await?;
    assert_eq!(told_of(&stage, first).await?, kinds([(owner, ON_PAGE)]));
    let heard = announced(&mut signals)?;
    assert!(heard.contains(&hear(vec![admin])), "{heard:?}");
    stage.close().await
}

/// A comment whose stored words cannot be read mentioned nobody, as far as anybody can tell. Whoever is
/// mentioned in what is written over it is asked about again, and keeps the notification that they had.
#[tokio::test]
async fn words_over_a_comment_that_could_not_be_read_take_nothing_from_whom_they_mention()
-> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, page) = (&stage.db, &stage.world.a, stage.pages.extended);
    let (owner, admin) = (a.owner.id, a.admin.id);
    let new = thread_for("Who comes? ", &[admin])?;
    let thread = db.create_thread(&stage.guest, page, &new).await?;
    let first = thread.first.id;
    let told = kinds([(owner, ON_PAGE), (admin, MENTION)]);
    assert_eq!(told_of(&stage, first).await?, told);
    let had = ids(&stage, &stage.admin).await?;
    let spoil = "UPDATE comments SET body = 'null'::jsonb WHERE id = $1::uuid";
    let spoiled = stage.test_db.run(spoil, &[&first.0.to_string()]).await?;
    assert_eq!(spoiled, 1);

    let again = mentioning("Who comes? ", &[admin])?;
    db.change_comment(&stage.guest, (page, thread.id, first), &again)
        .await?;
    assert_eq!(told_of(&stage, first).await?, told);
    // It is the one that they had, and not a new one in its place.
    assert_eq!(ids(&stage, &stage.admin).await?, had);
    assert_eq!(db.unread(&stage.admin).await?, Unread::counted(1));
    stage.close().await
}

/// A notification says what its comment is to its person now. Somebody who was told of an answer, and is
/// mentioned in it later, has a mention from then on, and an answer again when the mention goes. They are
/// not told a second time: what they have read stays read, and there is one row.
#[tokio::test]
async fn a_notification_follows_what_its_comment_says_and_stays_as_it_was_read() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, page) = (&stage.db, &stage.world.a, stage.pages.extended);
    let guest = a.guest.id;
    let new = thread_for("Who books?", &[])?;
    let thread = db.create_thread(&stage.guest, page, &new).await?;
    let plain = mentioning("I do. ", &[])?;
    let answer = db.add_comment(&stage.member, (page, thread.id), &plain);
    let answer = answer.await?.id;
    let at = (page, thread.id, answer);
    assert_eq!(told_of(&stage, answer).await?, kinds([(guest, REPLY)]));
    let theirs = ids(&stage, &stage.guest).await?;
    db.set_notification_state(&stage.guest, theirs[0], READ)
        .await?;

    let with = mentioning("I do. ", &[guest])?;
    for (says, kind) in [(&with, MENTION), (&plain, REPLY), (&with, MENTION)] {
        db.change_comment(&stage.member, at, says).await?;
        assert_eq!(told_of(&stage, answer).await?, kinds([(guest, kind)]));
        let now = inbox(&stage, &stage.guest).await?;
        assert_eq!(now.len(), 1);
        assert_eq!((now[0].id, now[0].state), (theirs[0], READ));
    }
    stage.close().await
}

/// A change asks again only about the people whose mention came or went. What everybody else was told of the
/// comment stays as it was, whatever became of its thread since, and whoever was not told of it then is not
/// told by a change that is not about them.
#[tokio::test]
async fn a_change_touches_only_those_whose_mention_came_or_went() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, page) = (&stage.db, &stage.world.a, stage.pages.extended);
    let (owner, admin, guest) = (a.owner.id, a.admin.id, a.guest.id);
    let grant = |change| SetGrant {
        grantee: Grantee::User { user_id: guest },
        change,
    };
    // The owner, who made the page, begins a thread. The guest answers, and cannot open the page any more
    // when the member answers: the guest is not told of that.
    let new = thread_for("Who books?", &[])?;
    let thread = db.create_thread(&stage.owner, page, &new).await?;
    let plain = mentioning("I do. ", &[])?;
    db.add_comment(&stage.guest, (page, thread.id), &plain)
        .await?;
    db.set_page_grant(&stage.owner, page, grant(GrantChange::Remove))
        .await?;
    let answer = db.add_comment(&stage.member, (page, thread.id), &plain);
    let answer = answer.await?.id;
    assert_eq!(told_of(&stage, answer).await?, kinds([(owner, REPLY)]));
    let level = AccessLevel::Comment;
    db.set_page_grant(&stage.owner, page, grant(GrantChange::Set { level }))
        .await?;
    // The first comment goes: the owner wrote nothing before the answer now.
    let _ = db
        .delete_comment(&stage.owner, (page, thread.id, thread.first.id))
        .await?;
    let with = mentioning("I do. ", &[admin])?;
    db.change_comment(&stage.member, (page, thread.id, answer), &with)
        .await?;
    let told = kinds([(owner, REPLY), (admin, MENTION)]);
    assert_eq!(told_of(&stage, answer).await?, told);

    // In another thread the answer becomes the first comment, on a page that the owner made: a change that
    // mentions the admin does not say so to the owner.
    let thread = db.create_thread(&stage.owner, page, &new).await?;
    let answer = db.add_comment(&stage.member, (page, thread.id), &plain);
    let answer = answer.await?.id;
    let _ = db
        .delete_comment(&stage.owner, (page, thread.id, thread.first.id))
        .await?;
    db.change_comment(&stage.member, (page, thread.id, answer), &with)
        .await?;
    assert_eq!(told_of(&stage, answer).await?, told);
    stage.close().await
}

/// Before a program changes a comment, its person reads how many people that tells who were not told
/// before. Whoever is mentioned again, or was told of the comment for another reason, is none of them.
#[tokio::test]
async fn a_change_by_a_program_says_whom_it_tells_now() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, page) = (&stage.db, &stage.world.a, stage.pages.extended);
    let (owner, admin) = (a.owner.id, a.admin.id);
    let new = thread_for("Who books?", &[])?;
    let thread = db.create_thread(&stage.member, page, &new).await?;
    let at = (page, thread.id, thread.first.id);
    let approver = Always::new(false);
    let asking = stage.member.clone().asking(approver.clone());
    // The owner made the page and has a notification of the thread: only the admin is new.
    for (people, told) in [(vec![owner, admin], 1), (vec![owner], 0), (vec![], 0)] {
        let says = mentioning("Who books? ", &people)?;
        let changed = db.change_comment(&asking, at, &says).await;
        assert_eq!(refusal(changed), Some(Refusal::NOT_APPROVED));
        let asked = approver.asked().pop().context("nobody was asked")?;
        let Deed::Comments { what, .. } = asked else {
            anyhow::bail!("{asked:?}");
        };
        assert_eq!(what, CommentDeed::Change { told }, "{people:?}");
    }
    assert_eq!(stored(&stage).await?, 1);
    stage.close().await
}
