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

fn live() -> Arc<Live<StoredTurn>> {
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
        ("[[s1]] and [", "[[s1]] and "),
        // Two pages in one mark.
        ("On the third [[s1, s2]].", "On the third [[s1, s2]]."),
        ("On the third [[s1, s", "On the third "),
        ("On the third [[s1, s123, s4567", "On the third "),
        // It is something else.
        ("a [[wik", "a [[wik"),
        ("a [[wiki link that goes on", "a [[wiki link that goes on"),
        ("", ""),
    ] {
        assert_eq!(without_half_a_mark(text), shown);
    }
}

#[tokio::test(start_paused = true)]
async fn whoever_waits_hears_of_what_is_new_and_of_nothing_after_a_while() {
    let live = live();
    let first = live.now();
    let seen = first.revision;
    assert_eq!(first.shown().answer.as_str(), "");

    let began = Instant::now();
    let write = async {
        advance(Duration::from_secs(3)).await;
        live.write("On the ");
        live.write("third.");
    };
    tokio::join!(live.news(seen), write);
    // Both pieces are in one answer.
    assert_eq!(began.elapsed(), Duration::from_secs(3) + PACE);
    let came = live.now();
    let now = came.revision;
    assert_eq!(now, seen.next().next());
    assert_eq!(came.shown().answer.as_str(), "On the third.");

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
            live.news(live.now().revision).await;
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
    let id = live.now().turn.id;
    let seat = turns.put(id, Arc::clone(&live));
    let over = async {
        advance(Duration::from_secs(1)).await;
        drop(seat);
    };
    let began = Instant::now();
    let seen = live.now().revision;
    tokio::join!(live.news(seen), live.is_out(), over);
    assert_eq!(began.elapsed(), Duration::from_secs(1) + PACE);
    assert!(lock(&turns.by_id).is_empty());
}

#[test]
fn deleting_a_conversation_stops_what_is_answered_in_it() {
    let turns = Arc::new(LiveTurns::default());
    let (one, other) = (live(), live());
    let _seats = [&one, &other].map(|live| turns.put(live.now().turn.id, Arc::clone(live)));
    turns.stop_in(one.of);
    assert!(one.stopped.is_cancelled() && !other.stopped.is_cancelled());
}

/// A model that never stops fills no memory, and nobody goes through all of that while others wait for it.
#[test]
fn an_answer_is_kept_up_to_what_can_be_stored() {
    let live = live();
    let piece = "é".repeat(100_000);
    for _ in 0..10 {
        live.write(&piece);
    }
    let now = live.now();
    assert_eq!(now.text.len(), LONGEST);
    let kept = now.shown().answer;
    assert_eq!(kept.as_str().chars().count(), AnswerText::MAX_CHARS);
    live.begin_anew();
    assert_eq!(live.now().text, "");
}

#[tokio::test(start_paused = true)]
async fn what_somebody_has_one_of_ends_when_they_ask_for_another() {
    let (first, second) = (live(), live());
    let began = Instant::now();
    first.stop();
    first.is_not_wanted().await;
    // Stopped, it is still there to be read, and nobody else has asked for another one.
    second.replaced.cancel();
    second.is_forgotten().await;
    assert_eq!(began.elapsed(), Duration::ZERO);
    first.is_forgotten().await;
    assert_eq!(began.elapsed(), GONE_AFTER);
}

/// Two presses at the same moment: whichever comes second ends the other one, and never do both go on.
#[test]
fn of_several_at_the_same_moment_one_goes_on() {
    let whose = (WorkspaceId::generate(), UserId::generate());
    for _ in 0..200 {
        let turns = Arc::new(LiveTurns::default());
        let together = std::sync::Barrier::new(4);
        let seats: Vec<_> = std::thread::scope(|scope| {
            let ask = || {
                let new = Live::new(whose, AiConversationId::generate(), turn());
                together.wait();
                turns.put_alone(new.now().turn.id, Arc::new(new))
            };
            let asked: Vec<_> = (0..4).map(|_| scope.spawn(ask)).collect();
            asked.into_iter().map(|it| it.join().unwrap()).collect()
        });
        let going = seats
            .iter()
            .filter(|seat| !seat.live.stopped.is_cancelled());
        assert_eq!(going.count(), 1);
    }
}

/// There is no moment in between at which nobody would say that it is answered.
#[test]
fn a_question_is_here_from_before_it_is_stored_until_its_end_is() {
    let all = Arc::new(LiveTurns::default());
    let (id, other) = (AiTurnId::generate(), AiTurnId::generate());
    let beginning = all.begins(id);
    assert!(all.is_here(id) && !all.is_here(other));
    let seat = all.put(id, live());
    drop(beginning);
    assert!(all.is_here(id));
    drop(seat);
    assert!(!all.is_here(id));
    // Nobody knows whether this one was stored.
    drop(all.begins(other));
    assert!(!all.is_here(other));
}
