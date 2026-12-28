//! A question to the assistant: what is stored when it begins and when it ends, and who may ask when.

use anyhow::{Context as _, Result};
use zettel_api::{
    AiTurnFailure, AiTurnId, AiTurnStanding, AiTurnState, ApiErrorCode, PageId, WorkspaceRole,
};
use zettel_db::Refusal;
use zettel_db::assistant::{AnswerText, AskedTurn, Ended, GoOn, Lookup, NotBegun, Tokens, TurnEnd};

use super::asked::{Asking, answer, question, talk};
use crate::support::{refusal, refused_as, scope};

#[tokio::test]
async fn a_question_is_stored_when_it_is_asked_and_once_more_with_all_of_its_answer() -> Result<()>
{
    let t = Asking::begin().await?;
    let (root, child) = (t.pages.root, t.pages.child);
    let mut turn = t.ask("When is the rent due?").await?;
    let running = t.turns().await?;
    assert_eq!(running.len(), 1);
    assert_eq!(running[0].state, AiTurnState::Running);
    assert_eq!(
        (running[0].answer.as_str(), running[0].sources.len()),
        ("", 0)
    );
    assert_eq!(running[0].question.as_str(), "When is the rent due?");

    // A page has one number in a conversation, in the order in which the model was given something of it.
    assert_eq!(
        [turn.give(root), turn.give(child), turn.give(root)],
        [Some(1), Some(2), Some(1)]
    );
    assert_eq!(turn.given(), [root, child]);
    assert_eq!((turn.cited(2), turn.cited(3)), (Some(child), None));
    turn.look_up(Lookup::Search {
        words: "rent due".to_owned().try_into()?,
    });
    turn.look_up(Lookup::Page { page: child });
    for kind in [Lookup::Recent, Lookup::Spaces, Lookup::Tags] {
        turn.look_up(kind);
    }
    // Nothing of that is stored before the end.
    assert_eq!(t.turns().await?, running);
    let used = Tokens {
        input: 1200,
        cached: 90_000,
        output: 300,
    };
    let text = answer("On the third [[s2]].");
    let ended = t.db.end_ai_turn(turn, TurnEnd::Done, &text, used).await?;
    assert_eq!(ended, Ended::Stored);

    let stored = t.turns().await?;
    assert_eq!(stored[0].state, AiTurnState::Done);
    assert_eq!(stored[0].answer, text);
    assert_eq!(stored[0].sources, [(1, root), (2, child)]);
    let looked_up: Vec<_> = stored[0].looked_up.iter().collect();
    assert_eq!(
        format!("{looked_up:?}"),
        "[search, page, recent, spaces, tags]"
    );
    assert_eq!(stored[0].looked_up[1], Lookup::Page { page: child });
    let counted = "SELECT concat_ws(' ', input_tokens, cached_tokens, output_tokens, model, origin,
                                    CASE WHEN ended_at >= started_at THEN 'ended' END)
                     FROM ai_turns";
    assert_eq!(
        t.test_db.texts(counted, &[]).await?,
        [Some(
            "1200 90000 300 made-up-large http://127.0.0.1:9 ended".to_owned()
        )]
    );

    // The next question calls the pages by the numbers that they have, and rests only on what it was given.
    let mut next = t.ask("And the deposit?").await?;
    assert_eq!(next.cited(2), None, "nothing was given yet");
    let restricted = t.pages.restricted;
    assert_eq!(
        [next.give(child), next.give(restricted)],
        [Some(2), Some(3)]
    );
    t.end(next, TurnEnd::Stopped, "It is").await?;
    let stored = t.turns().await?;
    assert_eq!(stored[1].sources, [(2, child), (3, restricted)]);
    assert_eq!(stored[1].state, AiTurnState::Stopped);
    t.test_db.close().await
}

#[tokio::test]
async fn each_way_a_turn_ends_is_read_as_it_was_stored() -> Result<()> {
    let t = Asking::begin().await?;
    let tomorrow = serde_json::from_str(r#""2031-01-01T00:00:00Z""#)?;
    let ends = [
        TurnEnd::Done,
        TurnEnd::Stopped,
        TurnEnd::CutOff,
        TurnEnd::Declined,
        TurnEnd::OverLimit {
            resets_at: tomorrow,
        },
        TurnEnd::Failed {
            why: AiTurnFailure::NotReached,
        },
        TurnEnd::Failed {
            why: AiTurnFailure::SignedOut,
        },
    ];
    for end in ends {
        let turn = t.ask("And then?").await?;
        t.end(turn, end, "So far").await?;
    }
    let stored = t.turns().await?;
    let states: Vec<_> = stored.iter().map(|turn| turn.state).collect();
    let expected: Vec<_> = ends.into_iter().map(AiTurnState::from).collect();
    assert_eq!(states, expected);

    // A long answer is stored up to what a row takes, by characters.
    let long = "é".repeat(AnswerText::MAX_CHARS + 1);
    let turn = t.ask("Everything, please").await?;
    let long = AnswerText::cut(long);
    let ended =
        t.db.end_ai_turn(turn, TurnEnd::CutOff, &long, Tokens::default());
    assert_eq!(ended.await?, Ended::Stored);
    let stored = t.turns().await?;
    let kept = stored.last().context("no turn")?.answer.as_str();
    assert_eq!(kept.chars().count(), AnswerText::MAX_CHARS);
    t.test_db.close().await
}

#[tokio::test]
async fn one_question_of_a_person_is_answered_at_a_time_in_a_workspace() -> Result<()> {
    let t = Asking::begin().await?;
    let elsewhere = talk(&t.db, &t.member, "Something else").await?;
    let running = t.ask("When is the rent due?").await?;
    let again = t.try_ask("And the deposit?").await;
    assert_eq!(refused_as(again), Some(ApiErrorCode::Conflict));
    let text = question("In another conversation of mine")?;
    let asked = AskedTurn {
        conversation: elsewhere,
        question: &text,
        instead_of: None,
    };
    let busy = t.db.begin_ai_turn(&t.member, asked).await;
    assert_eq!(refused_as(busy), Some(ApiErrorCode::Conflict));
    assert_eq!(t.turns().await?.len(), 1);

    // Somebody else asks meanwhile.
    let of_owner = talk(&t.db, &t.owner, "Mine").await?;
    let asked = AskedTurn {
        conversation: of_owner,
        ..asked
    };
    let theirs = t.db.begin_ai_turn(&t.owner, asked).await?;
    assert!(theirs.is_ok(), "{theirs:?}");

    t.end(running, TurnEnd::Done, "On the third.").await?;
    let asked = AskedTurn {
        conversation: elsewhere,
        ..asked
    };
    let free = t.db.begin_ai_turn(&t.member, asked).await?;
    assert!(free.is_ok(), "{free:?}");
    t.test_db.close().await
}

#[tokio::test]
async fn only_the_last_question_is_asked_again_and_the_one_before_counts_no_more() -> Result<()> {
    let t = Asking::begin().await?;
    let first = t.answered("On the third.", &[]).await?;
    let second = t.answered("Two months of rent.", &[]).await?;
    let text = question("And the deposit, in numbers?")?;
    let instead_of = |turn: AiTurnId| AskedTurn {
        conversation: t.conversation,
        question: &text,
        instead_of: Some(turn),
    };
    for not_last in [first, AiTurnId::generate()] {
        let refused = t.db.begin_ai_turn(&t.member, instead_of(not_last)).await;
        assert_eq!(refused_as(refused), Some(ApiErrorCode::Conflict));
    }
    let standing = async || {
        let turns = t.turns().await?;
        anyhow::Ok(turns.iter().map(|it| it.standing).collect::<Vec<_>>())
    };
    assert_eq!(standing().await?, [AiTurnStanding::Kept; 2]);

    let again = t.db.begin_ai_turn(&t.member, instead_of(second)).await?;
    let again = again.ok().context("not begun")?;
    let (kept, replaced) = (AiTurnStanding::Kept, AiTurnStanding::Replaced);
    assert_eq!(standing().await?, [kept, replaced, kept]);
    // What was replaced is not said to the model again.
    assert_eq!(t.may_send(&again).await?.0, ["On the third."]);
    t.test_db.close().await
}

#[tokio::test]
async fn a_question_is_not_begun_without_an_assistant_an_agreement_or_a_conversation() -> Result<()>
{
    let t = Asking::begin().await?;
    let (db, a) = (&t.db, &t.world.a);
    let text = question("When is the rent due?")?;
    let asked = |conversation| AskedTurn {
        conversation,
        question: &text,
        instead_of: None,
    };
    // The admin has not agreed.
    let admin = scope(db, &a.admin, a.id).await?;
    let of_admin = talk(db, &admin, "Mine").await?;
    let not_agreed = db.begin_ai_turn(&admin, asked(of_admin)).await?;
    assert_eq!(not_agreed.err(), Some(NotBegun::NotAgreed));
    // In somebody else's conversation nobody asks, and is not told why they could not.
    let theirs = db.begin_ai_turn(&admin, asked(t.conversation)).await;
    assert_eq!(refusal(theirs)?, Refusal::NO_CONVERSATION);

    db.change_role(&t.owner, a.member.id, WorkspaceRole::Guest)
        .await?;
    let guest = db.begin_ai_turn(&t.member, asked(t.conversation)).await;
    assert_eq!(refused_as(guest), Some(ApiErrorCode::Forbidden));
    db.change_role(&t.owner, a.member.id, WorkspaceRole::Member)
        .await?;
    // What they had agreed to went with the role.
    let asked_anew = t.try_ask("When is the rent due?").await?;
    assert_eq!(asked_anew.err(), Some(NotBegun::NotAgreed));

    db.choose_assistant(&t.owner, None).await?;
    let of_owner = talk(db, &t.owner, "Mine").await?;
    let off = db.begin_ai_turn(&t.owner, asked(of_owner)).await?;
    assert_eq!(off.err(), Some(NotBegun::Off));
    assert_eq!(t.kept().await?, [Some("3 0 0 0 0".to_owned())]);
    t.test_db.close().await
}

/// A server that stops in the middle of an answer has stored the question and nothing of the answer.
#[tokio::test]
async fn a_turn_that_the_server_stopped_in_is_said_to_be_interrupted_at_the_next_start()
-> Result<()> {
    let t = Asking::begin().await?;
    t.answered("On the third.", &[]).await?;
    let mut turn = t.ask("And the deposit?").await?;
    turn.give(t.pages.root);
    t.may_send(&turn).await?;

    assert_eq!(t.db.interrupt_ai_turns().await?, 1);
    assert_eq!(t.db.interrupt_ai_turns().await?, 0);
    let stored = t.turns().await?;
    let states: Vec<_> = stored.iter().map(|turn| turn.state).collect();
    assert_eq!(states, [AiTurnState::Done, AiTurnState::Interrupted]);
    assert_eq!(
        (stored[1].answer.as_str(), stored[1].sources.len()),
        ("", 0)
    );

    // Whatever still held the turn stores nothing over that, and is not told to go on.
    let late = t.db.go_on_with_ai_turn(&turn, 100).await?;
    assert!(matches!(late, GoOn::NotThere), "{late:?}");
    let text = answer("Two months");
    let late =
        t.db.end_ai_turn(turn, TurnEnd::Done, &text, Tokens::default());
    assert_eq!(late.await?, Ended::NotThere);
    assert_eq!(t.turns().await?, stored);

    // And the person asks again.
    let again = t.ask("And the deposit?").await?;
    assert_eq!(t.may_send(&again).await?.0, ["On the third."]);
    t.test_db.close().await
}

/// A row takes so many pages and lookups, and a turn that wants more is told so.
#[tokio::test]
async fn a_turn_rests_on_no_more_pages_than_a_row_takes() -> Result<()> {
    let t = Asking::begin().await?;
    let mut turn = t.ask("Everything, please").await?;
    let given: Vec<_> = (0..310).map(|_| turn.give(PageId::generate())).collect();
    assert_eq!(given.iter().flatten().count(), 300);
    assert_eq!(given[299], Some(300));
    assert_eq!(given[300], None);
    for _ in 0..210 {
        turn.look_up(Lookup::Tags);
    }
    t.end(turn, TurnEnd::Done, "That is all.").await?;
    let stored = t.turns().await?;
    assert_eq!(
        (stored[0].sources.len(), stored[0].looked_up.len()),
        (300, 200)
    );
    t.test_db.close().await
}
