use std::pin::Pin;
use std::task::Poll;

use futures_util::poll;
use proptest::prelude::*;

use super::*;

const PATIENCE: Duration = Duration::from_secs(20);

impl Key for u32 {}

type Turning = Pin<Box<dyn Future<Output = Result<Place<u32>, AppError>>>>;

fn line(running: (usize, usize), waiting: (usize, usize)) -> FairLine<u32> {
    let room = |running, waiting| Room { running, waiting };
    FairLine::new(Size {
        in_all: room(running.0, waiting.0),
        for_each: room(running.1, waiting.1),
        around: &[],
        crowd: 0,
    })
}

/// Everybody who has come, and what has become of them.
struct Crowd {
    line: FairLine<u32>,
    waiting: Vec<(u32, Turning)>,
    running: Vec<Place<u32>>,
    refused: Vec<u32>,
}

impl Crowd {
    fn new(line: FairLine<u32>) -> Self {
        Self {
            line,
            waiting: Vec::new(),
            running: Vec::new(),
            refused: Vec::new(),
        }
    }

    async fn come(&mut self, key: u32, times: usize) {
        for _ in 0..times {
            let line = self.line.clone();
            let turn = async move { line.turn(key, PATIENCE).await };
            self.waiting.push((key, Box::pin(turn)));
            self.look().await;
        }
        // Whoever was refused for the last one was looked at before that.
        self.look().await;
    }

    async fn look(&mut self) {
        for (key, mut turn) in std::mem::take(&mut self.waiting) {
            // Without the limit on how much one task may get done, or the last ones would seem to wait.
            match poll!(tokio::task::unconstrained(turn.as_mut())) {
                Poll::Pending => self.waiting.push((key, turn)),
                Poll::Ready(Ok(place)) => self.running.push(place),
                Poll::Ready(Err(_)) => self.refused.push(key),
            }
        }
    }

    fn running(&self, key: u32) -> usize {
        self.running.iter().filter(|place| place.key == key).count()
    }

    fn waiting(&self, key: u32) -> usize {
        self.waiting
            .iter()
            .filter(|(other, _)| *other == key)
            .count()
    }

    fn refused(&self, key: u32) -> usize {
        self.refused.iter().filter(|other| **other == key).count()
    }
}

#[tokio::test(start_paused = true)]
async fn whoever_has_most_waiting_is_refused_and_not_whoever_comes_next() {
    let mut crowd = Crowd::new(line((2, 1), (10, 8)));
    // Those who hold the places do not let go of them.
    crowd.come(8, 1).await;
    crowd.come(9, 1).await;
    crowd.come(1, 8).await;
    crowd.come(2, 2).await;
    assert_eq!((crowd.waiting(1), crowd.waiting(2)), (8, 2));
    crowd.come(3, 4).await;
    assert_eq!((crowd.waiting(1), crowd.refused(1)), (4, 4));
    assert_eq!((crowd.waiting(3), crowd.refused(3)), (4, 0));
    // With as many as anybody they are the ones to go, or they could push out each other for ever.
    crowd.come(3, 1).await;
    assert_eq!((crowd.waiting(3), crowd.refused(3)), (4, 1));
    // More than one may have wait nowhere, however empty it is.
    let mut crowd = Crowd::new(line((2, 1), (10, 3)));
    crowd.come(1, 9).await;
    assert_eq!(
        (crowd.running(1), crowd.waiting(1), crowd.refused(1)),
        (1, 3, 5)
    );
}

#[tokio::test(start_paused = true)]
async fn whoever_has_many_gets_no_more_until_others_have_as_many() {
    let mut crowd = Crowd::new(line((6, 6), (100, 50)));
    let running = |crowd: &Crowd| [1, 2, 3].map(|key| crowd.running(key));
    crowd.come(1, 20).await;
    assert_eq!(running(&crowd), [3, 0, 0], "the rest is for others");
    crowd.come(2, 20).await;
    crowd.come(3, 20).await;
    assert_eq!(running(&crowd), [3, 2, 1]);
    // The first one has waited longest, and has most.
    let first = crowd.running.iter().position(|place| place.key == 1);
    crowd.running.remove(first.unwrap());
    crowd.look().await;
    assert_eq!(running(&crowd), [2, 2, 1], "one is kept for the next");
}

/// As five accounts can that never read what they get.
#[tokio::test(start_paused = true)]
async fn however_many_take_all_they_can_the_next_one_finds_a_place() {
    let mut line = line((200, 32), (380, 96));
    line.size.crowd = 420;
    let mut crowd = Crowd::new(line);
    for hog in 1..=5 {
        crowd.come(hog, 500).await;
    }
    tokio::time::advance(STUCK).await;
    for person in 10..13 {
        crowd.come(person, 60).await;
        assert!(crowd.running(person) > 0, "nothing for {person}");
        assert_eq!(crowd.refused(person), 0);
    }
}

/// The first two keep what they have, and the others get on. There are ten more than there is room for.
#[tokio::test(start_paused = true)]
async fn a_crowd_may_wait_while_it_gets_on_and_those_who_are_stuck_may_not() {
    let mut line = line((3, 1), (20, 20));
    line.size.crowd = 10;
    let mut crowd = Crowd::new(line);
    for key in [1, 2, 3] {
        crowd.come(key, 11).await;
    }
    assert_eq!((crowd.waiting.len(), crowd.refused.len()), (30, 0));
    let moment = STUCK / 4 * 3;
    for _ in 0..2 {
        tokio::time::advance(moment).await;
        let third = crowd.running.iter().position(|place| place.key == 3);
        crowd.running.remove(third.unwrap());
        // Once it is their turn, those who wait look again. Nobody new has come.
        crowd.look().await;
        crowd.look().await;
    }
    assert_eq!(
        (crowd.refused(1), crowd.refused(2), crowd.refused(3)),
        (4, 4, 0)
    );
    // However well they get on, there is an end to it.
    crowd.come(4, 13).await;
    assert_eq!((crowd.waiting(1), crowd.waiting(2)), (0, 0));
    assert_eq!((crowd.waiting(3), crowd.waiting(4)), (8, 13));
    for key in 5..8 {
        crowd.come(key, 10).await;
    }
    assert!(crowd.waiting.len() <= 30, "{}", crowd.waiting.len());
}

/// They wait for somebody else, however long that takes.
#[tokio::test(start_paused = true)]
async fn whoever_has_no_place_yet_is_not_stuck() {
    let mut line = line((1, 1), (4, 9));
    line.size.crowd = 10;
    let mut crowd = Crowd::new(line);
    crowd.come(1, 1).await;
    crowd.come(2, 5).await;
    crowd.come(3, 5).await;
    for _ in 0..3 {
        tokio::time::advance(STUCK).await;
        crowd.look().await;
        crowd.look().await;
    }
    assert_eq!((crowd.waiting(2), crowd.waiting(3)), (5, 5));
}

#[tokio::test(start_paused = true)]
async fn nobody_waits_longer_than_their_patience_or_is_remembered() {
    let mut crowd = Crowd::new(line((2, 1), (9, 9)));
    crowd.come(1, 3).await;
    tokio::time::advance(PATIENCE).await;
    crowd.look().await;
    assert_eq!((crowd.running(1), crowd.refused(1)), (1, 2));
    // Somebody whose turn it is, and who goes away before they hear of it.
    crowd.come(1, 1).await;
    crowd.running.clear();
    crowd.waiting.clear();
    assert!(crowd.line.people().by_key.is_empty());
}

/// A key and the tens and hundreds that it is in, as a /64 is in a /56 and a /48.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Nested(u32, u32);

impl Key for Nested {
    fn around(self) -> impl Iterator<Item = Self> {
        [1, 10, 100]
            .into_iter()
            .map(move |by| Self(self.0 / by * by, by))
    }
}

/// Somebody has a hundred keys, and uses each of them only a little.
#[tokio::test(start_paused = true)]
async fn many_keys_of_somebody_count_together() {
    let room = |running, waiting| Room { running, waiting };
    let line = FairLine::new(Size {
        in_all: room(48, 52),
        for_each: room(6, 48),
        around: &[7, 8],
        crowd: 200,
    });
    let come = |key: u32| {
        let line = line.clone();
        Box::pin(async move { line.turn(Nested(key, 1), PATIENCE).await })
    };
    let mut kept = Vec::new();
    // The first ten, then the hundred, all on their own.
    for (keys, most) in [(100..110, 7), (100..200, 8)] {
        for key in keys {
            let mut turn = come(key);
            if let Poll::Ready(Ok(place)) = poll!(tokio::task::unconstrained(turn.as_mut())) {
                kept.push(place);
            }
        }
        assert_eq!(kept.len(), most);
    }
    // Many more wait, one or a few for each key, and those who have places do not let go of them.
    let mut waiting: Vec<_> = (0..240).map(|key| come(100 + key % 100)).collect();
    for turn in &mut waiting {
        assert!(poll!(tokio::task::unconstrained(turn.as_mut())).is_pending());
    }
    tokio::time::advance(STUCK).await;
    for stranger in 3..8 {
        let mut turn = come(stranger * 100);
        let place = poll!(tokio::task::unconstrained(turn.as_mut()));
        assert!(matches!(place, Poll::Ready(Ok(_))), "{stranger}: {place:?}");
        kept.extend(match place {
            Poll::Ready(place) => place.ok(),
            Poll::Pending => None,
        });
    }
}

/// They are as many as all others together, and are refused as one.
#[tokio::test(start_paused = true)]
async fn whoever_has_many_keys_waiting_is_refused_first() {
    let room = |running, waiting| Room { running, waiting };
    let line = FairLine::new(Size {
        in_all: room(2, 10),
        for_each: room(1, 8),
        around: &[1, 1],
        crowd: 0,
    });
    let come = |key: u32| {
        let line = line.clone();
        Box::pin(async move { line.turn(Nested(key, 1), PATIENCE).await })
    };
    let mut hog: Vec<_> = (100..111).map(come).collect();
    let mut places = Vec::new();
    for turn in &mut hog {
        places.push(poll!(tokio::task::unconstrained(turn.as_mut())));
    }
    let mut other = come(300);
    places.push(poll!(tokio::task::unconstrained(other.as_mut())));
    let running = places.iter().filter(|place| place.is_ready()).count();
    assert_eq!(running, 2, "{places:?}");
    // As many wait as may. Each of the others has as many waiting as any key of the first.
    let mut others = [come(301), come(302), come(303)];
    for turn in &mut others {
        let turn = poll!(tokio::task::unconstrained(turn.as_mut()));
        assert!(turn.is_pending(), "{turn:?}");
    }
    let mut refused = 0;
    for (turn, place) in hog.iter_mut().zip(&places) {
        if place.is_pending() {
            let turn = poll!(tokio::task::unconstrained(turn.as_mut()));
            refused += usize::from(matches!(turn, Poll::Ready(Err(_))));
        }
    }
    assert_eq!(refused, 3);
    for turn in &mut others {
        assert!(poll!(tokio::task::unconstrained(turn.as_mut())).is_pending());
    }
}

#[derive(Debug, Clone)]
enum Step {
    Come(u32),
    /// The running or waiting one at this place, counted round.
    Leave(usize),
    GiveUp(usize),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => (0..5_u32).prop_map(Step::Come),
        1 => any::<usize>().prop_map(Step::Leave),
        1 => any::<usize>().prop_map(Step::GiveUp),
    ]
}

proptest! {
    #[test]
    fn it_never_lets_in_too_many_and_keeps_no_more_places_free_than_it_has_to(
        steps in prop::collection::vec(step(), 1..120),
    ) {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        runtime.block_on(async {
            let mut crowd = Crowd::new(line((8, 4), (12, 6)));
            for step in steps {
                match step {
                    Step::Come(key) => crowd.come(key, 1).await,
                    Step::Leave(at) => {
                        let count = crowd.running.len();
                        if let Some(at) = at.checked_rem(count) {
                            crowd.running.remove(at);
                        }
                    }
                    Step::GiveUp(at) => {
                        let count = crowd.waiting.len();
                        if let Some(at) = at.checked_rem(count) {
                            drop(crowd.waiting.remove(at));
                        }
                    }
                }
                crowd.look().await;
                let (running, waiting) = (crowd.running.len(), crowd.waiting.len());
                prop_assert!(running <= 8 && waiting <= 12, "{} and {}", running, waiting);
                for key in 0..5 {
                    let (own, waits) = (crowd.running(key), crowd.waiting(key));
                    prop_assert!(own <= 4 && waits <= 6);
                    prop_assert!(waits == 0 || own >= 4.min(8 - running), "{} waits", key);
                }
            }
            crowd.running.clear();
            crowd.waiting.clear();
            prop_assert!(crowd.line.people().by_key.is_empty());
            Ok(())
        })?;
    }
}
