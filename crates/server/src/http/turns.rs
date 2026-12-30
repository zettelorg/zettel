//! How much runs at the same time for each key, and what happens to the rest: it waits its turn, in the
//! order in which it came. Whoever finds too many waiting already is refused.
//! Where one key could use up the room of all others, see `fair.rs`.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use super::shares::{Share, Shares};
use crate::app_error::AppError;

/// After how long somebody who was refused should come back. By then the queue has moved on.
pub(crate) const COME_BACK: Duration = Duration::from_secs(1);

/// One of something for each key that somebody uses: a semaphore, if nothing else is said. Clones share them, and
/// a key that nobody uses is forgotten.
#[derive(Debug)]
pub(crate) struct Lanes<K, T = Semaphore> {
    lanes: Arc<Mutex<HashMap<K, Weak<T>>>>,
}

impl<K, T> Clone for Lanes<K, T> {
    fn clone(&self) -> Self {
        Self {
            lanes: Arc::clone(&self.lanes),
        }
    }
}

impl<K, T> Default for Lanes<K, T> {
    fn default() -> Self {
        Self {
            lanes: Arc::default(),
        }
    }
}

impl<K: Eq + Hash, T> Lanes<K, T> {
    /// What `key` has, which `make` makes if nobody has it. It lives as long as somebody holds it.
    pub(crate) fn of(&self, key: K, make: impl FnOnce() -> T) -> Arc<T> {
        let mut lanes = self.lanes.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(lane) = lanes.get(&key).and_then(Weak::upgrade) {
            return lane;
        }
        lanes.retain(|_, lane| lane.strong_count() > 0);
        let lane = Arc::new(make());
        lanes.insert(key, Arc::downgrade(&lane));
        lane
    }

    /// How many keys are remembered.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.lanes.lock().unwrap().len()
    }
}

impl<K: Eq + Hash> Lanes<K> {
    /// The semaphore of `key`, with `size` places. It lives as long as somebody holds it or a permit of
    /// it.
    pub(crate) fn lane(&self, key: K, size: usize) -> Arc<Semaphore> {
        self.of(key, || Semaphore::new(size))
    }
}

/// What a key may have at the same time.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Room {
    pub(crate) running: usize,
    pub(crate) waiting: usize,
}

/// The turns of all keys. Clones share them.
#[derive(Debug, Clone)]
pub(super) struct Turns<K> {
    /// Everything that runs or waits.
    here: Shares<K>,
    running: Lanes<K>,
}

impl<K> Default for Turns<K> {
    fn default() -> Self {
        Self {
            here: Shares::default(),
            running: Lanes::default(),
        }
    }
}

/// The right to run, until it is dropped.
#[derive(Debug)]
pub(super) struct Turn<K: Eq + Hash> {
    // In this order, so that whoever comes next finds the place free that they were let in for.
    _running: Vec<OwnedSemaphorePermit>,
    _here: Share<K>,
}

/// Why there is no turn.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Missed {
    /// Too many wait already.
    NoRoom,
    /// Those before took too long.
    TooLate,
}

impl From<Missed> for AppError {
    fn from(missed: Missed) -> Self {
        match missed {
            Missed::NoRoom | Missed::TooLate => Self::RateLimited { wait: COME_BACK },
        }
    }
}

impl<K: Clone + Eq + Hash> Turns<K> {
    /// Waits for a turn that counts for each of the keys. Put the narrower ones first, always in the same
    /// order: whoever waits for one of them then takes no place of the wider ones.
    ///
    /// Nobody may ask for another turn while they hold one: two of those could wait for each other.
    ///
    /// Refuses if there is no room to wait, or after `patience`, which is `rate_limited` unless the caller knows better.
    pub(super) async fn turn(
        &self,
        wanted: &[(K, Room)],
        patience: Duration,
    ) -> Result<Turn<K>, Missed> {
        let most = |(key, room): &(K, Room)| (key.clone(), room.running + room.waiting);
        let here = self.here.take(wanted.iter().map(most).collect());
        let here = here.ok_or(Missed::NoRoom)?;
        let running = tokio::time::timeout(patience, self.places(wanted)).await;
        Ok(Turn {
            _running: running.map_err(|_elapsed| Missed::TooLate)?,
            _here: here,
        })
    }

    async fn places(&self, wanted: &[(K, Room)]) -> Vec<OwnedSemaphorePermit> {
        let mut places = Vec::with_capacity(wanted.len());
        for (key, room) in wanted {
            let lane = self.running.lane(key.clone(), room.running);
            // An error would only mean that there is no limit: nobody closes the semaphores.
            places.extend(lane.acquire_owned().await.ok());
        }
        places
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATIENCE: Duration = Duration::from_secs(5);

    impl<K: Clone + Eq + Hash> Turns<K> {
        /// How many have a turn or wait for one, counted for the keys that `counts` takes. A test counts them
        /// here, so that it need not wait to see that nobody else comes.
        pub(in crate::http) fn in_line(&self, counts: impl Fn(&K) -> bool) -> usize {
            let here = self.here.open();
            let counted = here.iter().filter(|(key, _)| counts(key));
            counted.map(|(_, count)| count).sum()
        }
    }

    const ROOM: Room = Room {
        running: 2,
        waiting: 1,
    };

    #[tokio::test(start_paused = true)]
    async fn some_run_some_wait_and_the_rest_is_refused_at_once() {
        let turns = Turns::default();
        let ana = [("ana", ROOM)];
        let first = turns.turn(&ana, PATIENCE).await.unwrap();
        let _second = turns.turn(&ana, PATIENCE).await.unwrap();
        let mut third = Box::pin(turns.turn(&ana, PATIENCE));
        let a_moment = Duration::from_millis(1);
        assert!(tokio::time::timeout(a_moment, &mut third).await.is_err());
        let began = tokio::time::Instant::now();
        assert_eq!(turns.turn(&ana, PATIENCE).await.err(), Some(Missed::NoRoom));
        assert_eq!(began.elapsed(), Duration::ZERO, "it waited");
        // Somebody else does not wait for ana.
        turns.turn(&[("ben", ROOM)], PATIENCE).await.unwrap();
        drop(first);
        third.await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn nobody_waits_for_ever() {
        let turns = Turns::default();
        let ana = [("ana", ROOM)];
        let _first = turns.turn(&ana, PATIENCE).await.unwrap();
        let _second = turns.turn(&ana, PATIENCE).await.unwrap();
        let began = tokio::time::Instant::now();
        assert_eq!(
            turns.turn(&ana, PATIENCE).await.err(),
            Some(Missed::TooLate)
        );
        assert_eq!(began.elapsed(), PATIENCE);
        // Whoever gave up has left the queue.
        let mut next = Box::pin(turns.turn(&ana, PATIENCE));
        let a_moment = Duration::from_millis(1);
        assert!(tokio::time::timeout(a_moment, &mut next).await.is_err());
    }

    /// What fills the narrower one leaves room in the wider one.
    #[tokio::test(start_paused = true)]
    async fn a_turn_counts_for_all_of_its_keys() {
        let turns = Turns::default();
        let one = Room {
            running: 1,
            waiting: 1,
        };
        let narrow = [("programs", one), ("all", ROOM)];
        let running = turns.turn(&narrow, PATIENCE).await.unwrap();
        let mut waiting = Box::pin(turns.turn(&narrow, PATIENCE));
        let a_moment = Duration::from_millis(1);
        assert!(tokio::time::timeout(a_moment, &mut waiting).await.is_err());
        let refused = turns.turn(&narrow, PATIENCE).await.err();
        assert_eq!(refused, Some(Missed::NoRoom));
        let person = turns.turn(&[("all", ROOM)], PATIENCE).await.unwrap();
        drop((running, person));
        waiting.await.unwrap();
        turns.turn(&[("cy", ROOM)], PATIENCE).await.unwrap();
        assert!(turns.here.open().is_empty());
        assert_eq!(turns.running.len(), 1, "nobody is remembered for nothing");
    }
}
