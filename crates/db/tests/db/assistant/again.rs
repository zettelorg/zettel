//! What of a conversation goes to a provider again, and when a question that is being answered ends.
//!
//! A test that starts with [`begin`] has two answers from before: one for which the model read a page of the
//! team's space, and one after it for which it read nothing, and which was written with the first one before
//! it. The question that is running was given something of another page there. The other tests start with a
//! conversation in which nothing was asked, and say what they ask.

use anyhow::{Context as _, Result};
use zettel_api::{
    AccessLevel, AiChoice, AiTurnFailure, Grantee, PageId, RestorePage, SpaceAssistant,
    WorkspaceRole,
};
use zettel_db::assistant::{Over, RunningTurn, TurnEnd};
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

/// Some pages, by id.
fn pages(mut pages: Vec<PageId>) -> Vec<PageId> {
    pages.sort_by_key(|page| page.0);
    pages
}

/// What is left when the pages of the team's space are not there for the assistant: neither answer, because
/// the second one was written with the first one before it. Both pages are gone for the running question,
/// the one that it was given and the one that it has from the answers.
fn without_the_pages(t: &Asking) -> Sent {
    (Vec::new(), 2, pages(vec![t.pages.child, t.pages.root]))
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
    assert_eq!(t.may_send(&turn).await?, without_the_pages(&t));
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
    assert_eq!(t.may_send(&turn).await?, without_the_pages(&t));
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
    let all = pages(vec![t.pages.child, t.pages.root, never_there]);
    assert_eq!(t.may_send(&turn).await?, (Vec::new(), 2, all));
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
    // Whoever only looks whether it is over, while a provider is writing, is told the same.
    assert_eq!(
        db.is_ai_turn_over(&turn).await?,
        switched_off.map(Over::End)
    );
    // On again as it was, nobody has taken anything back.
    db.choose_assistant(&t.owner, Some(&choice(AssistantWorld::MODEL)?))
        .await?;
    assert_eq!(t.may_send(&turn).await?, everything());
    // Looking takes nothing of the day, also while the turn may go on.
    let counted = "SELECT counted::text FROM ai_usage ORDER BY day";
    let used = t.test_db.texts(counted, &[]).await?;
    assert_eq!(db.is_ai_turn_over(&turn).await?, None);
    assert_eq!(t.test_db.texts(counted, &[]).await?, used);

    db.end_session(&session_hash(&a.member)?).await?;
    let signed_out = AiTurnFailure::SignedOut;
    assert_eq!(t.ends(&turn).await?, failed(signed_out));
    assert_eq!(
        db.is_ai_turn_over(&turn).await?,
        failed(signed_out).map(Over::End)
    );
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
    assert_eq!(t.db.is_ai_turn_over(&turn).await?, Some(Over::NotThere));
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

/// What the questions of the member's conversation rest on, in their order: for each the numbers of its pages,
/// with a mark on those that it has from earlier answers.
async fn rests_on(t: &Asking) -> Result<Vec<String>> {
    let sql = "SELECT coalesce(string_agg(s.number || CASE WHEN s.from_before THEN '*' ELSE '' END, ' '
                                          ORDER BY s.number), '')
                 FROM ai_turns q LEFT JOIN ai_sources s ON s.workspace_id = q.workspace_id AND s.turn_id = q.id
                WHERE q.conversation_id = $1::uuid GROUP BY q.id ORDER BY q.id";
    let conversation = t.conversation.0.to_string();
    let rows = t.test_db.texts(sql, &[&conversation]).await?;
    Ok(rows.into_iter().flatten().collect())
}

const ON_THE_THIRD: &str = "The rent is due on the third [[s1]].";
const AS_A_LIST: &str = "- the rent: on the third";
const SHORTER: &str = "The third.";

/// "Say that again as a list" reads no page, and says all that the answer before it said. So it rests on
/// what that one rests on, and so does whatever repeats it in turn.
#[tokio::test]
async fn an_answer_that_repeats_an_earlier_one_goes_again_only_while_that_one_may() -> Result<()> {
    let t = Asking::begin().await?;
    let root = t.pages.root;
    t.answered(ON_THE_THIRD, &[root]).await?;
    t.answered(AS_A_LIST, &[]).await?;
    t.answered(SHORTER, &[]).await?;
    assert_eq!(rests_on(&t).await?, ["1", "1*", "1*"]);
    let all = || {
        [ON_THE_THIRD, AS_A_LIST, SHORTER]
            .map(str::to_owned)
            .to_vec()
    };
    let turn = t.ask("And the deposit?").await?;
    assert_eq!(t.may_send(&turn).await?, (all(), 0, Vec::new()));
    assert_eq!(rests_on(&t).await?, ["1", "1*", "1*", "1*"]);

    // The page is closed to the assistant: none of the three says again what was on it.
    let team = t.pages.team.id;
    let closed = SpaceAssistant::Closed;
    t.db.set_space_assistant(&t.owner, team, closed).await?;
    let none = (Vec::new(), 3, vec![root]);
    assert_eq!(t.may_send(&turn).await?, none);
    // Nor to a question that begins now, which rests on nothing by that.
    t.end(turn, TurnEnd::Stopped, "").await?;
    let next = t.ask("And now?").await?;
    assert_eq!(t.may_send(&next).await?, (Vec::new(), 3, Vec::new()));
    assert_eq!(rests_on(&t).await?, ["1", "1*", "1*", "1*", ""]);
    // Their person still reads all of them.
    let read: Vec<_> = t.turns().await?;
    let read: Vec<_> = read.iter().map(|turn| turn.answer.as_str()).collect();
    assert_eq!(read, [ON_THE_THIRD, AS_A_LIST, SHORTER, "", ""]);
    assert_eq!(t.turns().await?[2].sources, [(1, root)]);

    let open = SpaceAssistant::Open;
    t.db.set_space_assistant(&t.owner, team, open).await?;
    assert_eq!(t.may_send(&next).await?, (all(), 0, Vec::new()));
    // In the trash, and shared away from the person: the same.
    t.db.trash_page(&t.owner, root).await?;
    assert_eq!(t.may_send(&next).await?, none);
    t.db.restore_page(&t.owner, root, &RestorePage::Original)
        .await?;
    assert_eq!(t.may_send(&next).await?, (all(), 0, Vec::new()));
    let nobody = "DELETE FROM access_grants
                   WHERE access_list_id = $1::uuid AND user_id IS NULL AND group_id IS NULL";
    let list = t.pages.team.list.0.to_string();
    assert_eq!(t.test_db.run(nobody, &[&list]).await?, 1);
    assert_eq!(t.may_send(&next).await?, none);
    t.test_db.close().await
}

/// A page that the model reads in a turn which has it from an earlier answer already is one of the turn's own
/// from then on, with the number that it has.
#[tokio::test]
async fn a_page_from_an_earlier_answer_that_is_read_again_keeps_its_number() -> Result<()> {
    let t = Asking::begin().await?;
    let (root, child) = (t.pages.root, t.pages.child);
    t.answered(ON_THE_THIRD, &[root]).await?;
    let mut turn = t.ask("And the deposit?").await?;
    assert_eq!(t.go_ahead(&turn, 100).await?.from_before(), [(1, root)]);
    assert_eq!(turn.give(child), Some(2));
    assert_eq!(t.go_ahead(&turn, 100).await?.from_before(), [(1, root)]);
    assert_eq!(rests_on(&t).await?, ["1", "1* 2"]);
    // The model reads the page of before itself, after the last call: that is written down with the answer.
    assert_eq!(turn.give(root), Some(1));
    t.end(turn, TurnEnd::Done, "Two months [[s2]].").await?;
    assert_eq!(rests_on(&t).await?, ["1", "1 2"]);
    let stored = t.turns().await?;
    assert_eq!(stored[1].sources, [(1, root), (2, child)]);
    assert!(stored[1].from_before.is_empty(), "{stored:?}");

    // The same before a call. The turn names the page itself from then on.
    let mut next = t.ask("Thanks").await?;
    let both = [(1, root), (2, child)];
    assert_eq!(t.go_ahead(&next, 100).await?.from_before(), both);
    assert_eq!(next.give(root), Some(1));
    let may = t.go_ahead(&next, 100).await?;
    assert_eq!(
        (may.from_before(), next.cited(1)),
        (&[(2, child)][..], Some(root))
    );
    assert_eq!(rests_on(&t).await?, ["1", "1 2", "1 2*"]);
    assert_eq!(t.turns().await?[2].from_before, [child]);
    // A page has its number from one row, that of the turn in which the model was first given it. The next
    // question reads those rows and no others.
    let numbered = "SELECT string_agg(s.number::text, ' ' ORDER BY s.number)
                      FROM ai_turns q JOIN ai_sources s ON s.workspace_id = q.workspace_id AND s.turn_id = q.id
                     WHERE q.conversation_id = $1::uuid AND s.numbered GROUP BY q.id ORDER BY q.id";
    let conversation = t.conversation.0.to_string();
    let numbered = t.test_db.texts(numbered, &[&conversation]).await?;
    assert_eq!(numbered, [Some("1".to_owned()), Some("2".to_owned())]);
    // A page that is gone is not named any more, also not as what an answer rested on.
    t.db.trash_page(&t.owner, child).await?;
    let may = t.go_ahead(&next, 100).await?;
    assert_eq!((may.from_before(), may.gone()), (&[][..], &[child][..]));
    assert_eq!(may.left_out(), 1);
    t.test_db.close().await
}

/// An answer goes again to the address that it went to, whatever the agreements say: two of them can be of
/// the same moment.
#[tokio::test]
async fn an_answer_goes_to_no_other_address_under_an_agreement_of_the_same_moment() -> Result<()> {
    let (t, turn) = begin().await?;
    t.end(turn, TurnEnd::Stopped, "").await?;
    let elsewhere = "http://127.0.0.1:10";
    let agreed = "INSERT INTO ai_agreements (workspace_id, user_id, origin, agreed_at)
                  SELECT workspace_id, user_id, $2, agreed_at FROM ai_agreements WHERE user_id = $1::uuid";
    let member = t.world.a.member.id.0.to_string();
    assert_eq!(t.test_db.run(agreed, &[&member, elsewhere]).await?, 1);
    let moved = "UPDATE ai_connections SET origin = $2, address = $2 || '/v1' WHERE id = $1::uuid";
    let connection = t.assistant.connection.0.to_string();
    t.test_db.run(moved, &[&connection, elsewhere]).await?;
    let there = t.ask("And the deposit?").await?;
    assert_eq!(t.may_send(&there).await?, nothing_of_before());
    t.test_db.close().await
}

/// The pages of a question that is being answered, as they are written down: number, page and the state of
/// the question.
async fn written_down(t: &Asking, turn: &RunningTurn) -> Result<Vec<String>> {
    let sql = "SELECT concat_ws(' ', s.number, s.page_id, q.state)
                 FROM ai_sources s JOIN ai_turns q ON q.workspace_id = s.workspace_id AND q.id = s.turn_id
                WHERE s.turn_id = $1::uuid ORDER BY s.number";
    let rows = t.test_db.texts(sql, &[&turn.id().0.to_string()]).await?;
    Ok(rows.into_iter().flatten().collect())
}

/// Whether an answer may go to a provider again is decided by the pages that are written down for it. So a
/// page is written down before a call can carry its text, and not when the answer is stored.
#[tokio::test]
async fn a_page_is_written_down_before_a_call_can_carry_its_text() -> Result<()> {
    let t = Asking::begin().await?;
    let (root, child) = (t.pages.root, t.pages.child);
    let mut turn = t.ask("What is due?").await?;
    let line = |number: u32, page: PageId, state: &str| format!("{number} {} {state}", page.0);

    // The model has asked for the page, and nothing has gone to it yet.
    assert_eq!(turn.give(child), Some(1));
    assert!(written_down(&t, &turn).await?.is_empty());
    // Whoever is about to call the provider asks first, and by then it is there.
    t.may_send(&turn).await?;
    assert_eq!(written_down(&t, &turn).await?, [line(1, child, "running")]);
    assert_eq!([turn.give(root), turn.give(child)], [Some(2), Some(1)]);
    t.may_send(&turn).await?;
    let both = |state: &str| [line(1, child, state), line(2, root, state)];
    assert_eq!(written_down(&t, &turn).await?, both("running"));

    // A page that the model was told of after the last call is written down with the answer.
    let late = t.pages.extended;
    assert_eq!(turn.give(late), Some(3));
    let id = turn.id();
    t.end(turn, TurnEnd::Stopped, "On the third [[s1]].")
        .await?;
    let sql = "SELECT concat_ws(' ', number, page_id) FROM ai_sources WHERE turn_id = $1::uuid ORDER BY number";
    let stored = t.test_db.texts(sql, &[&id.0.to_string()]).await?;
    let wanted = [(1, child), (2, root), (3, late)]
        .map(|(number, page)| Some(format!("{number} {}", page.0)));
    assert_eq!(stored, wanted);
    t.test_db.close().await
}
