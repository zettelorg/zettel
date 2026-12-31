//! Who is told of a comment, and who is not.

use anyhow::Result;
use zettel_api::{NotificationState, PartOf, UserId};
use zettel_db::Scope;

use super::{MENTION, ON_PAGE, REPLY, hear, kinds, mentioning, stored, thread_for, told_of};
use crate::support::scope;
use crate::tree::support::{Stage, VIEW, announced, same_list};

/// Whoever made the page hears of a new thread, the writers of a thread of an answer, and whoever is
/// mentioned of the comment that does. **One person has one row for one comment, of the first kind that
/// fits: a mention before an answer, and an answer before a comment on one's page. Nobody is told of what
/// they wrote.** `told_of` fails on a second row.
#[tokio::test]
async fn the_maker_the_writers_and_the_mentioned_are_told_once() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, page) = (&stage.db, &stage.world.a, stage.pages.extended);
    let (owner, admin, member, guest) = (a.owner.id, a.admin.id, a.member.id, a.guest.id);
    let mut signals = db.signals();
    let pages = same_list(stage.pages.extended_list, &[page]);

    // The owner made the page. The guest mentions the admin, and themselves.
    let new = thread_for("Who books? ", &[admin, guest])?;
    let thread = db.create_thread(&stage.guest, page, &new).await?;
    let first = thread.first.id;
    let expected = kinds([(owner, ON_PAGE), (admin, MENTION)]);
    assert_eq!(told_of(&stage, first).await?, expected);
    let heard = announced(&mut signals)?;
    assert_eq!(heard, [hear(vec![owner, admin]), pages.clone()]);

    // The member answers and mentions the owner, who has not written there: only the guest is answered.
    let at = (page, thread.id);
    let says = mentioning("I do. ", &[owner]);
    let second = db.add_comment(&stage.member, at, &says?).await?.id;
    let expected = kinds([(guest, REPLY), (owner, MENTION)]);
    assert_eq!(told_of(&stage, second).await?, expected);
    let heard = announced(&mut signals)?;
    assert_eq!(heard, [hear(vec![guest, owner]), pages.clone()]);

    // The guest answers and mentions the member, who wrote there: that is one row, and it is the mention.
    // The owner made the page and did not write in the thread: an answer is not for them.
    let says = mentioning("Thanks. ", &[member]);
    let third = db.add_comment(&stage.guest, at, &says?).await?.id;
    assert_eq!(told_of(&stage, third).await?, kinds([(member, MENTION)]));

    // The owner answers: both who wrote hear of it, and the owner does not.
    let says = mentioning("Good.", &[]);
    let fourth = db.add_comment(&stage.owner, at, &says?).await?.id;
    let expected = kinds([(guest, REPLY), (member, REPLY)]);
    assert_eq!(told_of(&stage, fourth).await?, expected);

    // On a page that the writer made, a thread without a mention tells nobody, and nobody hears of an inbox.
    let before = stored(&stage).await?;
    announced(&mut signals)?;
    let new = thread_for("Mine.", &[])?;
    let own = db.create_thread(&stage.owner, page, &new).await?;
    assert_eq!(told_of(&stage, own.first.id).await?, kinds([]));
    assert_eq!(announced(&mut signals)?, [pages]);
    assert_eq!(stored(&stage).await?, before);
    stage.close().await
}

/// Everybody of the two workspaces and nobody's, with who they are in the first one.
async fn everybody(stage: &Stage) -> Result<Vec<(UserId, Option<Scope>)>> {
    let (db, world) = (&stage.db, &stage.world);
    let (a, b) = (&world.a, &world.b);
    let both = scope(db, &world.both, a.id).await?;
    Ok(vec![
        (a.owner.id, Some(stage.owner.clone())),
        (a.admin.id, Some(stage.admin.clone())),
        (a.member.id, Some(stage.member.clone())),
        (a.guest.id, Some(stage.guest.clone())),
        (world.both.id, Some(both)),
        (world.outsider.id, None),
        (world.instance_admin.id, None),
        (b.owner.id, None),
        (b.member.id, None),
        (b.guest.id, None),
    ])
}

/// **Nobody is told of a page that they cannot open at that moment.** The member writes on every page that
/// they can, mentions everybody there is, and answers a thread in which everybody has written. Who is told
/// is then exactly who the one rule lets read the page (`page_access`), but for the member: not the owner
/// of a restricted page that they made, nobody of a private space, no guest without a grant, and nobody of
/// another workspace or of none, whose mention is stored all the same.
#[tokio::test]
async fn only_who_can_open_the_page_is_told() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, pages) = (&stage.db, &stage.world.a, &stage.pages);
    let everybody = everybody(&stage).await?;
    let all: Vec<UserId> = everybody.iter().map(|(person, _)| *person).collect();
    let fixture = zettel_test_support::fixtures::Comments::new(&stage.test_db, a);
    let mut readers_of = Vec::new();
    for page in [
        pages.root,
        pages.child,
        pages.restricted,
        pages.extended,
        pages.shared,
        pages.diary,
    ] {
        let mut readers = Vec::new();
        for (person, scope) in &everybody {
            let reads = match scope {
                Some(scope) => db.page_access(scope, page, VIEW).await.is_ok(),
                None => false,
            };
            if reads && *person != a.member.id {
                readers.push(*person);
            }
        }
        let new = thread_for("All: ", &all)?;
        let thread = db.create_thread(&stage.member, page, &new).await?;
        let told: Vec<UserId> = told_of(&stage, thread.first.id)
            .await?
            .into_keys()
            .collect();
        assert_eq!(
            sorted(told),
            sorted(readers.clone()),
            "a thread on {page:?}"
        );

        // Everybody has written in this thread, by whatever way, and it is answered without a mention.
        for actor in [
            &a.owner,
            &a.admin,
            &a.guest,
            &stage.world.both,
            &stage.world.b.member,
        ] {
            let line = zettel_test_support::fixtures::words("Me too.");
            fixture.answer((page, thread.id), actor, &line).await?;
        }
        let says = mentioning("So.", &[])?;
        let answer = db.add_comment(&stage.member, (page, thread.id), &says);
        let told = told_of(&stage, answer.await?.id).await?;
        assert!(told.values().all(|kind| kind == REPLY.as_str()), "{told:?}");
        let told: Vec<UserId> = told.into_keys().collect();
        assert_eq!(
            sorted(told),
            sorted(readers.clone()),
            "an answer on {page:?}"
        );
        readers_of.push(readers.len());
    }
    // What the pages are: everybody of the team, nobody else on the restricted one, the guest on the
    // extended one, the admin on the shared one, and the diary is the member's alone.
    assert_eq!(readers_of, [3, 3, 0, 4, 1, 0]);
    stage.close().await
}

fn sorted(mut people: Vec<UserId>) -> Vec<UserId> {
    people.sort();
    people
}

/// Somebody who was removed a moment before is not told, as a writer of the thread or as the one mentioned,
/// and neither is somebody whose grant is gone. Nothing fails over them.
#[tokio::test]
async fn whoever_has_just_lost_the_page_is_not_told() -> Result<()> {
    let (stage, comments) = super::commented().await?;
    let (db, a, page) = (&stage.db, &stage.world.a, stage.pages.extended);
    let (member, guest) = (a.member.id, a.guest.id);
    // The member asked in `open` and the guest answered.
    let open = (page, comments.open);
    db.remove_member(&stage.owner, member).await?;
    let says = mentioning("Still there? ", &[member]);
    let answer = db.add_comment(&stage.admin, open, &says?).await?.id;
    assert_eq!(told_of(&stage, answer).await?, kinds([(guest, REPLY)]));

    let none = zettel_api::SetGrant {
        grantee: zettel_api::Grantee::User { user_id: guest },
        change: zettel_api::GrantChange::Remove,
    };
    db.set_page_grant(&stage.owner, page, none).await?;
    let says = mentioning("And you? ", &[guest]);
    let answer = db.add_comment(&stage.admin, open, &says?).await?.id;
    assert_eq!(told_of(&stage, answer).await?, kinds([]));
    stage.close().await
}

/// A change tells whoever is mentioned now and was not before. Whoever is not mentioned any more, and whom
/// the comment is for in no other way, loses the notification of it if they have not read it, and keeps it
/// if they have. The same words again tell nobody, and somebody who knows of the comment already is not told
/// of it a second time: their notification says that they are mentioned from then on.
#[tokio::test]
async fn a_change_tells_who_is_mentioned_now() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, page) = (&stage.db, &stage.world.a, stage.pages.extended);
    let (owner, admin, member) = (a.owner.id, a.admin.id, a.member.id);
    let new = thread_for("Who comes? ", &[admin, member])?;
    let thread = db.create_thread(&stage.guest, page, &new).await?;
    let (first, at) = (thread.first.id, (page, thread.id, thread.first.id));
    let told = kinds([(owner, ON_PAGE), (admin, MENTION), (member, MENTION)]);
    assert_eq!(told_of(&stage, first).await?, told);
    let mut signals = db.signals();
    let pages = same_list(stage.pages.extended_list, &[page]);

    // The same words.
    let same = mentioning("Who comes? ", &[admin, member])?;
    db.change_comment(&stage.guest, at, &same).await?;
    assert_eq!(told_of(&stage, first).await?, told);
    assert!(
        super::is_silent(&mut signals),
        "the same words are no change"
    );

    // The member has read theirs, the admin has not. Neither is mentioned any more, and the owner is, who
    // knows of the comment already.
    let theirs = db
        .notifications(&stage.member, None, PartOf::default())
        .await?;
    let theirs = theirs.items[0].id;
    db.set_notification_state(&stage.member, theirs, NotificationState::Read)
        .await?;
    announced(&mut signals)?;
    let other = mentioning("Who comes? ", &[owner])?;
    db.change_comment(&stage.guest, at, &other).await?;
    let told = kinds([(owner, MENTION), (member, MENTION)]);
    assert_eq!(told_of(&stage, first).await?, told);
    let heard = announced(&mut signals)?;
    assert_eq!(heard, [hear(vec![owner, admin]), pages.clone()]);
    assert_eq!(stored(&stage).await?, 2);

    // The admin is mentioned again, and is told again.
    let again = mentioning("Who comes? ", &[owner, admin])?;
    db.change_comment(&stage.guest, at, &again).await?;
    let told = kinds([(owner, MENTION), (member, MENTION), (admin, MENTION)]);
    assert_eq!(told_of(&stage, first).await?, told);
    assert_eq!(announced(&mut signals)?, [hear(vec![admin]), pages]);
    stage.close().await
}
