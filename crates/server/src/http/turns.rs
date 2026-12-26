//! Taking turns, when something is done for many and only a few at a time.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use tokio::sync::{AcquireError, OwnedSemaphorePermit, Semaphore};

/// How many get a turn at once.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Places {
    pub(crate) in_all: usize,
    /// For one key, such as an account, so that nobody makes all others wait.
    pub(crate) for_each: usize,
}

/// Where everybody waits. Clones share it.
#[derive(Debug, Clone)]
pub(crate) struct Turns<K> {
    places: Places,
    all: Arc<Semaphore>,
    /// For each key that somebody is in line for, which keeps it alive.
    by_key: Arc<Mutex<HashMap<K, Weak<Semaphore>>>>,
}

/// The place where those with one key wait.
#[derive(Debug, Clone)]
pub(crate) struct Line {
    own: Arc<Semaphore>,
    all: Arc<Semaphore>,
}

/// The right to do it, until it is dropped.
#[derive(Debug)]
pub(crate) struct Turn {
    _of_all: OwnedSemaphorePermit,
    _own: OwnedSemaphorePermit,
}

impl Line {
    /// Waits for a turn. Fails never: nobody closes the semaphores.
    pub(crate) async fn turn(self) -> Result<Turn, AcquireError> {
        // In this order, so that those who wait here take no place from others.
        let own = self.own.acquire_owned().await?;
        Ok(Turn {
            _of_all: self.all.acquire_owned().await?,
            _own: own,
        })
    }
}

impl<K: Eq + Hash> Turns<K> {
    pub(crate) fn new(places: Places) -> Self {
        Self {
            places,
            all: Arc::new(Semaphore::new(places.in_all)),
            by_key: Arc::default(),
        }
    }

    pub(crate) fn line(&self, key: K) -> Line {
        let mut known = self.by_key.lock().unwrap_or_else(PoisonError::into_inner);
        let own = known.get(&key).and_then(Weak::upgrade);
        let own = own.unwrap_or_else(|| {
            known.retain(|_, line| line.strong_count() > 0);
            let new = Arc::new(Semaphore::new(self.places.for_each));
            known.insert(key, Arc::downgrade(&new));
            new
        });
        Line {
            own,
            all: Arc::clone(&self.all),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::time::timeout;

    use super::*;

    const A_MOMENT: Duration = Duration::from_millis(50);

    #[tokio::test]
    async fn somebody_busy_does_not_make_others_wait() {
        let turns = Turns::new(Places {
            in_all: 4,
            for_each: 2,
        });
        let mut busy = Vec::new();
        for _ in 0..2 {
            busy.push(turns.line("ana").turn().await.unwrap());
        }
        let next = timeout(A_MOMENT, turns.line("ana").turn());
        assert!(next.await.is_err(), "it did not wait");
        let turn = timeout(A_MOMENT, turns.line("ben").turn());
        turn.await.unwrap().unwrap();
        busy.pop();
        turns.line("ana").turn().await.unwrap();
        // Nobody is remembered for nothing.
        drop(busy);
        let _line = turns.line("cleo");
        assert_eq!(turns.by_key.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn all_together_have_a_limit_too() {
        let turns = Turns::new(Places {
            in_all: 3,
            for_each: 2,
        });
        let mut busy = Vec::new();
        for key in 0..3 {
            busy.push(turns.line(key).turn().await.unwrap());
        }
        let next = timeout(A_MOMENT, turns.line(3).turn());
        assert!(next.await.is_err(), "it did not wait");
        busy.pop();
        turns.line(3).turn().await.unwrap();
    }
}
