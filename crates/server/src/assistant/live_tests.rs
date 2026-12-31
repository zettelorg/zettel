use tokio::time::{Instant, advance};
use zettel_api::{AiTurnStanding, AiTurnState};

use super::*;

fn turn() -> StoredTurn {
    StoredTurn {
        id: AiTurnId::generate(),
        question: "When is the rent due?".to_owned().try_into().unwrap(),
        answer: AnswerText::default(),
        state: AiTurnState::Running,
        standing: AiTurnStanding::Kept,
        sources: Vec::new(),
        from_before: Vec::new(),
        looked_up: Vec::new(),
        model: "made-up-large".to_owned().try_into().unwrap(),
        started_at: time::OffsetDateTime::UNIX_EPOCH.into(),
    }
}

fn live() -> Arc<Live> {
    Arc::new(Live::new(
        (WorkspaceId::generate(), UserId::generate()),
        AiConversationId::generate(),
        turn(),
    ))
}

#[test]
fn half_a_mark_is_not_shown() {
    for (text, shown) in [
        ("On the third [[s1]].", "On the third [[s1]]."),
        ("On the third [[s1]", "On the third "),
        ("On the third [[s", "On the third "),
        ("On the third [", "On the third "),
        ("[[s1]] and [[s2]]", "[[s1]] and [[s2]]"),
        ("[[s1]] and [[", "[[s1]] and "),
        // It is something else.
        ("a [[wiki link that goes on", "a [[wiki link that goes on"),
        ("", ""),
    ] {
        assert_eq!(without_half_a_mark(text), shown);
    }
}

#[tokio::test(start_paused = true)]
async fn whoever_waits_hears_of_what_is_new_and_of_nothing_after_a_while() {
    let live = live();
    let (first, seen) = live.now();
    assert_eq!(first.answer.as_str(), "");

    let began = Instant::now();
    let write = async {
        advance(Duration::from_secs(3)).await;
        live.change(|_, text| text.push_str("On the "));
        live.change(|_, text| text.push_str("third."));
    };
    tokio::join!(live.news(seen), write);
    // Both pieces are in one answer.
    assert_eq!(began.elapsed(), Duration::from_secs(3) + PACE);
    let (turn, now) = live.now();
    assert_eq!(
        (turn.answer.as_str(), now),
        ("On the third.", seen.next().next())
    );

    // What came before the question is news at once.
    let began = Instant::now();
    live.news(seen).await;
    assert_eq!(began.elapsed(), PACE);
    // And nothing new is an answer, too.
    let began = Instant::now();
    live.news(now).await;
    assert_eq!(began.elapsed(), WAIT);
}

#[tokio::test(start_paused = true)]
async fn an_answer_that_nobody_asks_for_is_not_wanted() {
    let live = live();
    let began = Instant::now();
    let reads = async {
        for _ in 0..3 {
            live.news(live.now().1).await;
        }
    };
    tokio::join!(live.is_not_wanted(), reads);
    assert_eq!(began.elapsed(), WAIT * 3 + GONE_AFTER);

    let began = Instant::now();
    live.stop();
    live.is_not_wanted().await;
    assert_eq!(began.elapsed(), Duration::ZERO);
}

#[tokio::test(start_paused = true)]
async fn whoever_waits_is_told_when_it_is_over() {
    let turns = Arc::new(LiveTurns::default());
    let live = live();
    let id = live.now().0.id;
    let seat = turns.put(id, Arc::clone(&live));
    let over = async {
        advance(Duration::from_secs(1)).await;
        drop(seat);
    };
    let began = Instant::now();
    let (_, seen) = live.now();
    tokio::join!(live.news(seen), live.is_out(), over);
    assert_eq!(began.elapsed(), Duration::from_secs(1) + PACE);
    assert!(lock(&turns.by_id).is_empty());
}

#[test]
fn deleting_a_conversation_stops_what_is_answered_in_it() {
    let turns = Arc::new(LiveTurns::default());
    let (one, other) = (live(), live());
    let _seats = [&one, &other].map(|live| turns.put(live.now().0.id, Arc::clone(live)));
    turns.stop_in(one.conversation);
    assert!(one.stopped.is_cancelled() && !other.stopped.is_cancelled());
}
