//! What of a conversation goes to a provider again, and when a question that is being answered ends.
//!
//! Every test has two answers from before: one that rests on a page of the team's space, and one that rests on
//! nothing. The question that is running was given something of another page there.

use anyhow::{Context as _, Result};
use zettel_api::{
    AccessLevel, AiChoice, AiTurnFailure, Grantee, PageId, SpaceAssistant, WorkspaceRole,
};
use zettel_db::assistant::{RunningTurn, TurnEnd};
use zettel_test_support::fixtures::{AssistantWorld, Tree};

use super::address;
use super::asked::{Asking, Sent};
use crate::support::{scope, session_hash};

const FROM_A_PAGE: &str = "On the third [[s1]].";
const FROM_NOTHING: &str = "You are welcome.";

/// Both answers, and nothing gone.
fn everything() -> Sent {
    (
        vec![FROM_A_PAGE.to_owned(), FROM_NOTHING.to_owned()],
        0,
        Vec::new(),
    )
}

/// What is left when the pages of the team's space are not there for the assistant.
fn without_the_pages(given: PageId) -> Sent {
    (vec![FROM_NOTHING.to_owned()], 1, vec![given])
}

/// Neither answer: both went under an agreement that does not stand any more, or to another address.
fn nothing_of_before() -> Sent {
    (Vec::new(), 2, Vec::new())
}

async fn begin() -> Result<(Asking, RunningTurn)> {
    let t = Asking::begin().await?;
    t.answered(FROM_A_PAGE, &[t.pages.root]).await?;
    t.answered(FROM_NOTHING, &[]).await?;
    let mut turn = t.ask("And the deposit?").await?;
    turn.give(t.pages.child).context("no room")?;
    anyhow::ensure!(t.may_send(&turn).await? == everything(), "not everything");
    Ok((t, turn))
}

fn failed(why: AiTurnFailure) -> Option<TurnEnd> {
    Some(TurnEnd::Failed { why })
}

#[tokio::test]
async fn nothing_of_a_space_goes_again_once_it_is_closed_to_the_assistant() -> Result<()> {
    let (t, turn) = begin().await?;
    let team = t.pages.team.id;
    let closed = SpaceAssistant::Closed;
    t.db.set_space_assistant(&t.owner, team, closed).await?;
    assert_eq!(t.may_send(&turn).await?, without_the_pages(t.pages.child));
    // It is asked each time, and is about now.
    let open = SpaceAssistant::Open;
    t.db.set_space_assistant(&t.owner, team, open).await?;
    assert_eq!(t.may_send(&turn).await?, everything());
    t.test_db.close().await
}

#[tokio::test]
async fn nothing_of_a_page_goes_again_once_it_is_shared_away_from_the_person() -> Result<()> {
    let (t, turn) = begin().await?;
    let list = t.pages.team.list.0.to_string();
    // The member reads the space because everybody does.
    let nobody = "DELETE FROM access_grants
                   WHERE access_list_id = $1::uuid AND user_id IS NULL AND group_id IS NULL";
    assert_eq!(t.test_db.run(nobody, &[&list]).await?, 1);
    assert_eq!(t.may_send(&turn).await?, without_the_pages(t.pages.child));
    // The owner still reads it. That is of no use to the member's conversation.
    let tree = Tree::new(&t.test_db, &t.world.a);
    tree.grant(t.pages.team.list, Grantee::Everyone, AccessLevel::View)
        .await?;
    assert_eq!(t.may_send(&turn).await?, everything());
    t.test_db.close().await
}

#[tokio::test]
async fn nothing_of_a_page_goes_again_once_it_is_in_the_trash_or_gone() -> Result<()> {
    let (t, mut turn) = begin().await?;
    // A page that is gone for good is still what an answer rested on.
    let never_there = PageId::generate();
    turn.give(never_there).context("no room")?;
    let (_, left_out, gone) = t.may_send(&turn).await?;
    assert_eq!((left_out, gone), (0, vec![never_there]));

    // The page below goes with the one above it.
    t.db.trash_page(&t.owner, t.pages.root).await?;
    let (answers, left_out, mut gone) = t.may_send(&turn).await?;
    gone.sort_by_key(|page| page.0);
    let mut expected = vec![t.pages.child, never_there];
    expected.sort_by_key(|page| page.0);
    assert_eq!((answers, left_out), (vec![FROM_NOTHING.to_owned()], 1));
    assert_eq!(gone, expected);
    t.test_db.close().await
}

#[tokio::test]
async fn nothing_goes_again_under_an_agreement_that_was_taken_back_and_given_anew() -> Result<()> {
    let (t, turn) = begin().await?;
    t.db.withdraw_from_ai(&t.member).await?;
    let not_agreed = failed(AiTurnFailure::NotAgreed);
    assert_eq!(t.ends(&turn).await?, not_agreed);
    // The question was asked under the agreement of before, and does not go on under another.
    t.db.agree_to_ai(&t.member, &address(AssistantWorld::ORIGIN)?)
        .await?;
    assert_eq!(t.ends(&turn).await?, not_agreed);
    t.end(turn, TurnEnd::Stopped, "It is").await?;

    let anew = t.ask("And the deposit?").await?;
    assert_eq!(t.may_send(&anew).await?, (Vec::new(), 3, Vec::new()));
    // What is answered from now on goes again.
    t.end(anew, TurnEnd::Done, "Two months of rent.").await?;
    let next = t.ask("Thanks").await?;
    let (answers, left_out, _) = t.may_send(&next).await?;
    assert_eq!(
        (answers, left_out),
        (vec!["Two months of rent.".to_owned()], 3)
    );
    t.test_db.close().await
}

#[tokio::test]
async fn nothing_goes_to_an_address_that_it_did_not_go_to_before() -> Result<()> {
    let (t, turn) = begin().await?;
    let connection = t.assistant.connection.0.to_string();
    // The admin of the server sends everything elsewhere.
    let moved = "UPDATE ai_connections SET origin = $2, address = $2 || '/v1' WHERE id = $1::uuid";
    let elsewhere = "http://127.0.0.1:10";
    t.test_db.run(moved, &[&connection, elsewhere]).await?;
    assert_eq!(t.ends(&turn).await?, failed(AiTurnFailure::NotAgreed));
    t.db.agree_to_ai(&t.member, &address(elsewhere)?).await?;
    // The question was asked for the address of before.
    assert_eq!(t.ends(&turn).await?, failed(AiTurnFailure::SwitchedOff));
    t.end(turn, TurnEnd::Stopped, "").await?;

    let anew = t.ask("And the deposit?").await?;
    assert_eq!(t.may_send(&anew).await?, nothing_of_before());
    t.end(anew, TurnEnd::Done, "Two months of rent.").await?;

    // Back where it was: the agreement to that address was never taken back, and what went there goes there
    // again. What went elsewhere in between does not.
    t.test_db
        .run(moved, &[&connection, AssistantWorld::ORIGIN])
        .await?;
    let back = t.ask("And at the old place?").await?;
    let (answers, left_out, _) = t.may_send(&back).await?;
    assert_eq!(answers, [FROM_A_PAGE, FROM_NOTHING]);
    assert_eq!(left_out, 1);
    t.test_db.close().await
}

#[tokio::test]
async fn nothing_goes_again_for_somebody_who_was_a_guest_in_between() -> Result<()> {
    let (t, turn) = begin().await?;
    let (db, a) = (&t.db, &t.world.a);
    db.change_role(&t.owner, a.member.id, WorkspaceRole::Guest)
        .await?;
    assert_eq!(t.ends(&turn).await?, failed(AiTurnFailure::SwitchedOff));
    t.end(turn, TurnEnd::Stopped, "").await?;
    db.change_role(&t.owner, a.member.id, WorkspaceRole::Member)
        .await?;
    // What they had agreed to went with the role, and they are asked anew.
    let member = scope(db, &a.member, a.id).await?;
    db.agree_to_ai(&member, &address(AssistantWorld::ORIGIN)?)
        .await?;
    let anew = t.ask("And the deposit?").await?;
    assert_eq!(t.may_send(&anew).await?, nothing_of_before());
    t.test_db.close().await
}

#[tokio::test]
async fn a_question_ends_when_its_person_signs_out_or_the_assistant_is_another_one() -> Result<()> {
    let (t, turn) = begin().await?;
    let (db, a) = (&t.db, &t.world.a);
    // Another model of the same connection: the agreement stands, and the question was for the one before.
    t.assistant.offer(&t.test_db, "made-up-small").await?;
    let choice = |model: &str| {
        anyhow::Ok(AiChoice {
            connection_id: t.assistant.connection,
            model: model.to_owned().try_into()?,
        })
    };
    db.choose_assistant(&t.owner, Some(&choice("made-up-small")?))
        .await?;
    let switched_off = failed(AiTurnFailure::SwitchedOff);
    assert_eq!(t.ends(&turn).await?, switched_off);
    db.choose_assistant(&t.owner, Some(&choice(AssistantWorld::MODEL)?))
        .await?;
    assert_eq!(t.may_send(&turn).await?, everything());

    db.choose_assistant(&t.owner, None).await?;
    assert_eq!(t.ends(&turn).await?, switched_off);
    // On again as it was, nobody has taken anything back.
    db.choose_assistant(&t.owner, Some(&choice(AssistantWorld::MODEL)?))
        .await?;
    assert_eq!(t.may_send(&turn).await?, everything());

    db.end_session(&session_hash(&a.member)?).await?;
    let signed_out = AiTurnFailure::SignedOut;
    assert_eq!(t.ends(&turn).await?, failed(signed_out));
    // The server stores how it ended for them, though nobody is signed in.
    t.end(turn, TurnEnd::Failed { why: signed_out }, "It is")
        .await?;
    t.test_db.close().await
}

#[tokio::test]
async fn a_question_whose_conversation_is_deleted_or_whose_person_has_left_is_not_there()
-> Result<()> {
    let (t, turn) = begin().await?;
    t.db.delete_ai_conversation(&t.member, t.conversation)
        .await?;
    assert_eq!(t.ends(&turn).await?, None);
    t.test_db.close().await?;

    let (t, turn) = begin().await?;
    t.db.remove_member(&t.owner, t.world.a.member.id).await?;
    assert_eq!(t.ends(&turn).await?, None);
    t.test_db.close().await
}

/// An answer that failed, was declined or has no text says nothing that could go again.
#[tokio::test]
async fn only_what_was_answered_goes_again() -> Result<()> {
    let (t, turn) = begin().await?;
    t.end(turn, TurnEnd::Declined, "I would rather not.")
        .await?;
    let failed = t.ask("Once more").await?;
    let not_reached = TurnEnd::Failed {
        why: AiTurnFailure::NotReached,
    };
    t.end(failed, not_reached, "It is").await?;
    let empty = t.ask("Once more").await?;
    t.end(empty, TurnEnd::Stopped, "").await?;
    let cut_off = t.ask("All of it").await?;
    t.end(cut_off, TurnEnd::CutOff, "First of all").await?;

    let next = t.ask("And now?").await?;
    let (answers, left_out, gone) = t.may_send(&next).await?;
    assert_eq!(answers, [FROM_A_PAGE, FROM_NOTHING, "First of all"]);
    assert_eq!((left_out, gone), (0, Vec::new()));
    t.test_db.close().await
}
