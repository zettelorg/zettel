//! A question to the assistant: what is stored when it begins and when it ends, and who may ask when.

use anyhow::{Context as _, Result};
use zettel_api::{
    AiRunningTurn, AiTurnFailure, AiTurnId, AiTurnStanding, AiTurnState, ApiErrorCode, Offered,
    PageId, PartOf, WIRE_LIMITS, WorkspaceRole,
};
use zettel_db::Refusal;
use zettel_db::assistant::{
    AnswerText, AskedTurn, Ended, GoOn, LONGEST_TURN, Limit, Lookup, NotBegun, Over, Tokens,
    TurnEnd,
};

use super::asked::{Asking, answer, answered_here, question, talk};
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
    let ended = t.db.end_ai_turn(&turn, TurnEnd::Done, &text, used).await?;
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
            limit: Limit::Workspace,
        },
        TurnEnd::Interrupted,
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
    let long = AnswerText::of(&long);
    let ended =
        t.db.end_ai_turn(&turn, TurnEnd::CutOff, &long, Tokens::default());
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
    assert_eq!(t.db.running_ai_turn(&t.member).await?, None);
    let running = t.ask("When is the rent due?").await?;
    // Whoever loads the page anew finds it, and nobody else does.
    let theirs = AiRunningTurn {
        conversation_id: t.conversation,
        turn_id: running.id(),
    };
    assert_eq!(t.db.running_ai_turn(&t.member).await?, Some(theirs));
    assert_eq!(t.db.running_ai_turn(&t.owner).await?, None);
    let again = t.try_ask("And the deposit?").await;
    assert_eq!(refused_as(again), Some(ApiErrorCode::Conflict));
    let text = question("In another conversation of mine")?;
    let asked = AskedTurn {
        conversation: elsewhere,
        question: &text,
        instead_of: None,
    };
    let busy = t.db.begin_ai_turn(&t.member, asked, answered_here()).await;
    assert_eq!(refused_as(busy), Some(ApiErrorCode::Conflict));
    assert_eq!(t.turns().await?.len(), 1);

    // Somebody else asks meanwhile.
    let of_owner = talk(&t.db, &t.owner, "Mine").await?;
    let asked = AskedTurn {
        conversation: of_owner,
        ..asked
    };
    let theirs = t.db.begin_ai_turn(&t.owner, asked, answered_here()).await?;
    assert!(theirs.is_ok(), "{theirs:?}");

    t.end(running, TurnEnd::Done, "On the third.").await?;
    assert_eq!(t.db.running_ai_turn(&t.member).await?, None);
    let asked = AskedTurn {
        conversation: elsewhere,
        ..asked
    };
    let free =
        t.db.begin_ai_turn(&t.member, asked, answered_here())
            .await?;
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
        let refused =
            t.db.begin_ai_turn(&t.member, instead_of(not_last), answered_here())
                .await;
        assert_eq!(refused_as(refused), Some(ApiErrorCode::Conflict));
    }
    let standing = async || {
        let turns = t.turns().await?;
        anyhow::Ok(turns.iter().map(|it| it.standing).collect::<Vec<_>>())
    };
    assert_eq!(standing().await?, [AiTurnStanding::Kept; 2]);

    let again =
        t.db.begin_ai_turn(&t.member, instead_of(second), answered_here())
            .await?;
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
    let not_agreed = db
        .begin_ai_turn(&admin, asked(of_admin), answered_here())
        .await?;
    assert_eq!(not_agreed.err(), Some(NotBegun::NotAgreed));
    // In somebody else's conversation nobody asks, and is not told why they could not.
    let theirs = db
        .begin_ai_turn(&admin, asked(t.conversation), answered_here())
        .await;
    assert_eq!(refusal(theirs)?, Refusal::NO_CONVERSATION);

    db.change_role(&t.owner, a.member.id, WorkspaceRole::Guest)
        .await?;
    let guest = db
        .begin_ai_turn(&t.member, asked(t.conversation), answered_here())
        .await;
    assert_eq!(refused_as(guest), Some(ApiErrorCode::Forbidden));
    db.change_role(&t.owner, a.member.id, WorkspaceRole::Member)
        .await?;
    // What they had agreed to went with the role.
    let asked_anew = t.try_ask("When is the rent due?").await?;
    assert_eq!(asked_anew.err(), Some(NotBegun::NotAgreed));

    db.choose_assistant(&t.owner, None).await?;
    let of_owner = talk(db, &t.owner, "Mine").await?;
    let off = db
        .begin_ai_turn(&t.owner, asked(of_owner), answered_here())
        .await?;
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
    turn.give(t.pages.root).context("no room")?;
    t.may_send(&turn).await?;

    assert_eq!(t.db.interrupt_ai_turns().await?, 1);
    assert_eq!(t.db.interrupt_ai_turns().await?, 0);
    let stored = t.turns().await?;
    let states: Vec<_> = stored.iter().map(|turn| turn.state).collect();
    assert_eq!(states, [AiTurnState::Done, AiTurnState::Interrupted]);
    // Of the answer nothing is there. The page that the model was given is: something of it went to the provider.
    assert_eq!(
        (stored[1].answer.as_str(), &stored[1].sources[..]),
        ("", &[(1, t.pages.root)][..])
    );

    // Whatever still held the turn stores nothing over that, and is not told to go on.
    let late = t.db.go_on_with_ai_turn(&turn, |_| 100).await?;
    assert!(matches!(late, GoOn::NotThere), "{late:?}");
    let text = answer("Two months");
    let late =
        t.db.end_ai_turn(&turn, TurnEnd::Done, &text, Tokens::default());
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
    // Pages that others only name leave room for what is found.
    let named: Vec<_> = (0..200)
        .map(|_| turn.give_aside(PageId::generate()))
        .collect();
    assert_eq!(named.iter().flatten().count(), 150);
    let again = *turn.given().last().context("nothing was given")?;
    assert_eq!(turn.give_aside(again), Some(150));
    let given: Vec<_> = (0..310).map(|_| turn.give(PageId::generate())).collect();
    assert_eq!(given.iter().flatten().count(), 150);
    assert_eq!(given[149], Some(300));
    assert_eq!(given[150], None);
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

/// What a model writes can have characters in it that no row takes, or that show nothing and turn around what
/// is beside them. They are left out where its text comes in, so no answer keeps a turn from ending.
#[tokio::test]
async fn nothing_that_a_model_writes_keeps_a_turn_from_ending() -> Result<()> {
    let t = Asking::begin().await?;
    let turn = t.ask("When is the rent due?").await?;
    // The last four say "send" in tag characters, which no screen shows.
    let wrote = "On the\0 third\u{202e}.\u{1b}[31m\r\n\tPaid \u{2066}by\u{2069} Mia\u{7f}\u{85}.\u{200b}\
                 \u{e0073}\u{e0065}\u{e006e}\u{e0064}";
    let text = AnswerText::of(wrote);
    assert_eq!(text.as_str(), "On the third.[31m\n\tPaid by Mia.");
    let ended =
        t.db.end_ai_turn(&turn, TurnEnd::Done, &text, Tokens::default());
    assert_eq!(ended.await?, Ended::Stored);
    assert_eq!(t.turns().await?[0].answer, text);
    // What is read back is what goes to the provider again.
    let next = t.ask("Thanks").await?;
    assert_eq!(t.may_send(&next).await?.0, [text.as_str()]);
    t.test_db.close().await
}

/// Something about the end of a turn that the database does not take.
const NO_LOOKUP_IS_STORED: &str = "
    CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS $$
    BEGIN RAISE EXCEPTION 'not this one'; END $$;
    CREATE TRIGGER refuse BEFORE INSERT ON ai_lookups FOR EACH ROW EXECUTE FUNCTION refuse();";

/// While a question is `running` its person asks nothing else. So whoever answers it keeps it until its end
/// is stored, and can always store one: an end that says nothing of what a provider wrote.
#[tokio::test]
async fn a_turn_whose_end_cannot_be_stored_is_ended_without_its_answer() -> Result<()> {
    let t = Asking::begin().await?;
    let mut turn = t.ask("When is the rent due?").await?;
    turn.give(t.pages.root).context("no room")?;
    t.may_send(&turn).await?;
    turn.look_up(Lookup::Tags);
    t.test_db.load(NO_LOOKUP_IS_STORED).await?;
    let text = answer("On the third [[s1]].");
    let none = Tokens::default();
    let failed = t.db.end_ai_turn(&turn, TurnEnd::Done, &text, none).await;
    assert!(failed.is_err(), "{failed:?}");
    // Nothing of it is stored, and the question is still being answered.
    let state_of = async || {
        let stored = t.turns().await?;
        anyhow::Ok((stored[0].state, stored[0].answer.as_str().to_owned()))
    };
    assert_eq!(state_of().await?, (AiTurnState::Running, String::new()));
    let busy = t.try_ask("And the deposit?").await;
    assert_eq!(refused_as(busy), Some(ApiErrorCode::Conflict));

    assert_eq!(t.db.fail_ai_turn(&turn).await?, Ended::Stored);
    let other = AiTurnState::Failed {
        why: AiTurnFailure::Other,
    };
    assert_eq!(state_of().await?, (other, String::new()));
    let stored = t.turns().await?;
    // The page that something went to the provider of was written down before.
    assert_eq!(stored[0].sources, [(1, t.pages.root)]);
    assert!(stored[0].looked_up.is_empty());
    // The end is stored once.
    assert_eq!(t.db.fail_ai_turn(&turn).await?, Ended::NotThere);
    let late = t.db.end_ai_turn(&turn, TurnEnd::Done, &text, none).await?;
    assert_eq!(late, Ended::NotThere);
    assert_eq!(t.turns().await?, stored);
    t.ask("And the deposit?").await?;
    t.test_db.close().await
}

/// A server that lost a question without stopping, or that could not reach the database at its end, leaves
/// it `running`. Its person is not kept waiting for the next start of a server.
#[tokio::test]
async fn a_question_that_runs_for_longer_than_one_may_ends_when_its_person_asks_the_next()
-> Result<()> {
    let t = Asking::begin().await?;
    let lost = t.ask("When is the rent due?").await?;
    let text = question("And mine?")?;
    let asked = AskedTurn {
        conversation: talk(&t.db, &t.owner, "Mine").await?,
        question: &text,
        instead_of: None,
    };
    let theirs = t.db.begin_ai_turn(&t.owner, asked, answered_here()).await?;
    assert!(theirs.is_ok(), "{theirs:?}");
    let began = "UPDATE ai_turns SET started_at = now() - make_interval(secs => $1::float8)";
    let longest = LONGEST_TURN.as_secs();

    // A minute less than a turn may take: somebody may still be answering it.
    let almost = (longest - 60).to_string();
    assert_eq!(t.test_db.run(began, &[&almost]).await?, 2);
    let busy = t.try_ask("And the deposit?").await;
    assert_eq!(refused_as(busy), Some(ApiErrorCode::Conflict));
    // A minute more: nobody is.
    let over = (longest + 60).to_string();
    assert_eq!(t.test_db.run(began, &[&over]).await?, 2);
    assert_eq!(t.db.running_ai_turn(&t.member).await?, None);
    t.ask("And the deposit?").await?;
    let stored = t.turns().await?;
    let states: Vec<_> = stored.iter().map(|turn| turn.state).collect();
    assert_eq!(states, [AiTurnState::Interrupted, AiTurnState::Running]);

    // Whatever still held it stores nothing over that, and is not told to go on.
    let late = t.db.go_on_with_ai_turn(&lost, |_| 100).await?;
    assert!(matches!(late, GoOn::NotThere), "{late:?}");
    let (text, none) = (answer("On the third."), Tokens::default());
    let late = t.db.end_ai_turn(&lost, TurnEnd::Done, &text, none).await?;
    assert_eq!(late, Ended::NotThere);
    assert_eq!(t.db.fail_ai_turn(&lost).await?, Ended::NotThere);
    assert_eq!(t.turns().await?, stored);
    // The question of somebody else is theirs to ask after: nobody ends it for them.
    let running = "SELECT count(*)::text FROM ai_turns WHERE state = 'running'";
    assert_eq!(t.test_db.texts(running, &[]).await?, [Some("2".to_owned())]);
    t.test_db.close().await
}

/// A conversation is read in parts from its end. A part has as many questions as weigh no more than it may:
/// an answer by its characters, and a page that it rests on by what a page takes at most.
#[tokio::test]
async fn a_part_of_a_conversation_weighs_no_more_than_it_may() -> Result<()> {
    let t = Asking::begin().await?;
    let half = "x".repeat(WIRE_LIMITS.assistant_part_chars / 2);
    let mut ids = Vec::new();
    for _ in 0..3 {
        ids.push(t.answered(&half, &[]).await?);
    }
    let part = async |wanted| {
        let read = t.db.ai_conversation(&t.member, t.conversation, wanted);
        let read = read.await?;
        let turns: Vec<_> = read.turns.iter().map(|turn| turn.id).collect();
        anyhow::Ok((turns, read.next))
    };
    // Two of them are exactly what a part may weigh.
    assert_eq!(
        part(PartOf::default()).await?,
        (vec![ids[2], ids[1]], Some(ids[1]))
    );
    assert_eq!(
        part(PartOf::behind(Some(ids[1]))).await?,
        (ids[..1].to_vec(), None)
    );
    // With a page that the last one rests on, it is more. The last one is always there.
    let last = t.answered(&half, &[t.pages.root]).await?;
    assert_eq!(part(PartOf::default()).await?, (vec![last], Some(last)));
    assert_eq!(
        part(PartOf::behind(Some(last))).await?,
        (vec![ids[2], ids[1]], Some(ids[1]))
    );
    t.test_db.close().await
}

/// The task that answered a question is gone and the server is not: whoever asked can say so, of their own.
#[tokio::test]
async fn a_question_that_nobody_answers_is_ended_by_its_person_alone() -> Result<()> {
    let t = Asking::begin().await?;
    let turn = t.ask("When is the rent due?").await?;
    assert_eq!(turn.context_tokens(), None);
    let id = turn.id();
    let of_owner = talk(&t.db, &t.owner, "Mine").await?;
    for (by, conversation) in [
        (&t.owner, t.conversation),
        (&t.owner, of_owner),
        (&t.member, of_owner),
    ] {
        // Of somebody else, or in another conversation: nothing is changed, and nothing is told.
        let refused = t.db.interrupt_ai_turn(by, conversation, id).await;
        if by.user_id() == t.owner.user_id() && conversation == of_owner {
            refused?;
        } else {
            assert_eq!(refusal(refused)?, Refusal::NO_CONVERSATION);
        }
        let read = t.db.ai_turn(by, conversation, id).await;
        assert_eq!(refusal(read)?, Refusal::NO_CONVERSATION);
    }
    let stored = t.db.ai_turn(&t.member, t.conversation, id).await?;
    assert_eq!(stored, t.turns().await?[0]);
    assert_eq!(stored.state, AiTurnState::Running);

    let end = || t.db.interrupt_ai_turn(&t.member, t.conversation, id);
    end().await?;
    let stored = t.db.ai_turn(&t.member, t.conversation, id).await?;
    assert_eq!(stored.state, AiTurnState::Interrupted);
    // The next question can be asked, and one that has ended stays as it ended.
    let known = "UPDATE ai_models SET context_tokens = 32000";
    assert_eq!(t.test_db.run(known, &[]).await?, 1);
    let mut next = t.ask("And the deposit?").await?;
    assert_eq!(next.context_tokens(), Some(32_000));
    let number = next.give(t.pages.root).context("no number")?;
    assert_eq!(next.numbered(), [(number, t.pages.root)]);
    let id = next.id();
    t.end(next, TurnEnd::Done, "Two months").await?;
    let done = t.db.ai_turn(&t.member, t.conversation, id).await?;
    t.db.interrupt_ai_turn(&t.member, t.conversation, id)
        .await?;
    assert_eq!(t.db.ai_turn(&t.member, t.conversation, id).await?, done);
    let pages = t.db.pages_of_ai_turn(&t.member, &done).await?;
    let pages: Vec<_> = pages.iter().map(|page| page.id).collect();
    assert_eq!(pages, [t.pages.root]);
    t.test_db.close().await
}

/// Its task, its person and whoever cleans up end it at the same moment. One of them does, and how it ended is told
/// in no other way afterwards, not even by a statement of somebody who knows nothing of all this.
#[tokio::test]
async fn a_question_ends_once_whoever_ends_it() -> Result<()> {
    let t = Asking::begin().await?;
    for _ in 0..8 {
        let turn = t.ask("When is the rent due?").await?;
        let (yes, no, used) = (answer("On the third"), answer("No idea"), Tokens::default());
        let (one, two, three, four) = tokio::join!(
            t.db.end_ai_turn(&turn, TurnEnd::Done, &yes, used),
            t.db.end_ai_turn(&turn, TurnEnd::Stopped, &no, used),
            t.db.fail_ai_turn(&turn),
            t.db.interrupt_ai_turn(&t.member, t.conversation, turn.id()),
        );
        let ends = [one?, two?, three?].into_iter();
        let stored = ends.filter(|end| *end == Ended::Stored).count();
        four?;
        let now = t.db.ai_turn(&t.member, t.conversation, turn.id()).await?;
        // The person's own way does not say whether it was the one.
        let by_person = usize::from(now.state == AiTurnState::Interrupted);
        assert_eq!(stored + by_person, 1, "{now:?}");
        let expected = match now.state {
            AiTurnState::Done => &yes,
            AiTurnState::Stopped => &no,
            AiTurnState::Running
            | AiTurnState::CutOff
            | AiTurnState::Declined
            | AiTurnState::OverLimit { .. }
            | AiTurnState::Failed { .. }
            | AiTurnState::Interrupted => &AnswerText::default(),
        };
        assert_eq!(now.answer, *expected);
        assert_eq!(t.db.interrupt_ai_turns().await?, 0);
        let still = t.db.ai_turn(&t.member, t.conversation, turn.id()).await?;
        assert_eq!(still, now);
    }
    for sql in [
        "UPDATE ai_turns SET state = 'running', failure = NULL, ended_at = NULL",
        "UPDATE ai_turns SET state = 'declined', failure = NULL",
        "UPDATE ai_turns SET ended_at = now()",
    ] {
        let refused = t.test_db.run(sql, &[]).await.unwrap_err();
        assert!(
            format!("{refused:#}").contains("stays as it ended"),
            "{refused:#}"
        );
    }
    t.test_db.close().await
}

/// The server without AI is no server that has nobody who agreed: there is no go-ahead at all.
#[tokio::test]
async fn there_is_no_go_ahead_on_a_server_without_ai() -> Result<()> {
    let t = Asking::begin().await?;
    let turn = t.ask("When is the rent due?").await?;
    let off = t.db.clone().with_ai(Offered::Off);
    let end = off.go_on_with_ai_turn(&turn, |_| 100).await?;
    let why = AiTurnFailure::SwitchedOff;
    assert!(
        matches!(end, GoOn::End(TurnEnd::Failed { why: it }) if it == why),
        "{end:?}"
    );
    let over = off.is_ai_turn_over(&turn).await?;
    assert_eq!(over, Some(Over::End(TurnEnd::Failed { why })));
    t.end(turn, TurnEnd::Failed { why }, "").await?;
    let text = question("And the deposit?")?;
    let asked = AskedTurn {
        conversation: t.conversation,
        question: &text,
        instead_of: None,
    };
    let begun = off.begin_ai_turn(&t.member, asked, answered_here()).await?;
    assert!(matches!(begun, Err(NotBegun::Off)), "{begun:?}");
    assert_eq!(t.turns().await?.len(), 1);
    t.test_db.close().await
}
