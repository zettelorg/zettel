//! Waiting in line, when something is done for many and only a few at a time, and everybody gets there in the
//! end. Where somebody can find too many before them and is refused, see `turns.rs`.

use std::hash::Hash;
use std::sync::Arc;

use tokio::sync::{AcquireError, OwnedSemaphorePermit, Semaphore};

use super::turns::Lanes;

/// How many get a turn at once.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Places {
    pub(crate) in_all: usize,
    /// For one key, such as an account, so that nobody makes all others wait.
    pub(crate) for_each: usize,
}

/// Where everybody waits. Clones share it.
#[derive(Debug, Clone)]
pub(crate) struct Lines<K> {
    places: Places,
    all: Arc<Semaphore>,
    by_key: Lanes<K>,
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

impl<K: Eq + Hash> Lines<K> {
    pub(crate) fn new(places: Places) -> Self {
        Self {
            places,
            all: Arc::new(Semaphore::new(places.in_all)),
            by_key: Lanes::default(),
        }
    }

    pub(crate) fn line(&self, key: K) -> Line {
        Line {
            own: self.by_key.lane(key, self.places.for_each),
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

    impl Line {
        /// How many other lines of this key there are. Whoever has a turn or waits for one has one, and so
        /// has whoever only keeps a `Line` for later. So it says how many are in line only to a test that
        /// knows how many are kept, or that sees none while nobody asks.
        pub(crate) fn others(&self) -> usize {
            Arc::strong_count(&self.own) - 1
        }
    }

    impl<K> Lines<K> {
        /// How many have a turn now, whatever their key. A test counts them here, so that it need not wait to
        /// see that nobody else gets one.
        pub(crate) fn turns_taken(&self) -> usize {
            self.places.in_all - self.all.available_permits()
        }
    }

    #[tokio::test]
    async fn somebody_busy_does_not_make_others_wait() {
        let lines = Lines::new(Places {
            in_all: 4,
            for_each: 2,
        });
        let mut busy = Vec::new();
        for _ in 0..2 {
            busy.push(lines.line("ana").turn().await.unwrap());
        }
        let next = timeout(A_MOMENT, lines.line("ana").turn());
        assert!(next.await.is_err(), "it did not wait");
        let turn = timeout(A_MOMENT, lines.line("ben").turn());
        turn.await.unwrap().unwrap();
        busy.pop();
        lines.line("ana").turn().await.unwrap();
        // Nobody is remembered for nothing.
        drop(busy);
        let _line = lines.line("cleo");
        assert_eq!(lines.by_key.len(), 1);
    }

    #[tokio::test]
    async fn a_line_that_is_only_kept_is_counted_like_one_that_waits() {
        let lines = Lines::new(Places {
            in_all: 1,
            for_each: 1,
        });
        let looks = lines.line("ana");
        assert_eq!(looks.others(), 0);
        let kept = lines.line("ana");
        let turn = kept.clone().turn().await.unwrap();
        let mut waits = Box::pin(lines.line("ana").turn());
        assert!(futures_util::poll!(&mut waits).is_pending());
        assert_eq!((looks.others(), lines.line("ben").others()), (3, 0));
        drop((turn, waits));
        assert_eq!(looks.others(), 1);
    }

    #[tokio::test]
    async fn all_together_have_a_limit_too() {
        let lines = Lines::new(Places {
            in_all: 3,
            for_each: 2,
        });
        let mut busy = Vec::new();
        for key in 0..3 {
            busy.push(lines.line(key).turn().await.unwrap());
        }
        let next = timeout(A_MOMENT, lines.line(3).turn());
        assert!(next.await.is_err(), "it did not wait");
        busy.pop();
        lines.line(3).turn().await.unwrap();
    }
}
