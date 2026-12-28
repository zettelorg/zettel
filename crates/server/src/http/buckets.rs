//! How often somebody may do something, or how much of it, over time.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How many keys one kind of limit remembers. Whoever can send from many addresses must not fill
/// the memory.
const MAX_KEYS: usize = 10_000;

/// `size` attempts at once, and after that one every `refill`. For amounts, an attempt is one unit of them.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Rate {
    pub(crate) size: u32,
    pub(crate) refill: Duration,
}

/// One bucket of attempts per key. An attempt takes one out, and time puts them back.
///
/// Of each bucket only the moment is stored at which it is full again. Every attempt moves it by
/// `refill`, so it also says how many are left.
#[derive(Debug)]
pub(crate) struct Buckets<K> {
    rate: Rate,
    full_at: Mutex<HashMap<K, Instant>>,
}

impl<K: Clone + Eq + Hash> Buckets<K> {
    pub(crate) fn new(rate: Rate) -> Self {
        Self {
            rate,
            full_at: Mutex::default(),
        }
    }

    /// Takes one attempt out, or says how long it is until there is one. That does not get longer
    /// by asking.
    pub(crate) fn take(&self, key: &K, now: Instant) -> Result<(), Duration> {
        self.take_many(key, 1, now)
    }

    /// The same for `amount` attempts together. More than a full bucket has takes a full one.
    pub(crate) fn take_many(&self, key: &K, amount: u32, now: Instant) -> Result<(), Duration> {
        let amount = amount.min(self.rate.size);
        let mut buckets = self.lock();
        let full_at = buckets.get(key).map_or(now, |full_at| (*full_at).max(now));
        let missing = full_at.duration_since(now);
        let wait = missing.saturating_sub(self.rate.refill * (self.rate.size - amount));
        if !wait.is_zero() {
            return Err(wait);
        }
        if buckets.len() >= MAX_KEYS && !buckets.contains_key(key) {
            make_room(&mut buckets, now);
        }
        buckets.insert(key.clone(), full_at + self.rate.refill * amount);
        Ok(())
    }

    pub(crate) fn give_back(&self, key: &K) {
        self.give_back_many(key, 1);
    }

    /// Puts back what [`take_many`](Self::take_many) took for the same `amount`.
    pub(crate) fn give_back_many(&self, key: &K, amount: u32) {
        let taken = self.rate.refill * amount.min(self.rate.size);
        if let Some(full_at) = self.lock().get_mut(key) {
            // A clock that has not run for so long has nothing before its start. The bucket only stays emptier then.
            *full_at = full_at.checked_sub(taken).unwrap_or(*full_at);
        }
    }

    /// Nothing that holds the lock can leave the map half changed, so a panic does not spoil it.
    pub(super) fn lock(&self) -> MutexGuard<'_, HashMap<K, Instant>> {
        self.full_at.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Forgets every bucket that is full, or else the fullest one: whoever has tried most often is
/// remembered longest.
fn make_room<K: Clone + Eq + Hash>(buckets: &mut HashMap<K, Instant>, now: Instant) {
    buckets.retain(|_, full_at| *full_at > now);
    if buckets.len() < MAX_KEYS {
        return;
    }
    let fullest = buckets.iter().min_by_key(|(_, full_at)| **full_at);
    if let Some(key) = fullest.map(|(key, _)| key.clone()) {
        buckets.remove(&key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: Rate = Rate {
        size: 3,
        refill: Duration::from_secs(10),
    };

    fn seconds(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn after_the_last_attempt_one_comes_back_at_a_time() {
        let buckets = Buckets::new(RATE);
        let now = Instant::now();
        for _ in 0..RATE.size {
            assert_eq!(buckets.take(&"ana", now), Ok(()));
        }
        assert_eq!(buckets.take(&"ana", now), Err(seconds(10)));
        assert_eq!(buckets.take(&"ben", now), Ok(()), "somebody else");
        // Being refused does not make the wait longer.
        assert_eq!(buckets.take(&"ana", now + seconds(4)), Err(seconds(6)));
        assert_eq!(buckets.take(&"ana", now + seconds(10)), Ok(()));
        assert_eq!(buckets.take(&"ana", now + seconds(10)), Err(seconds(10)));
        // A long time later it is full, and not fuller than that.
        let later = now + seconds(1000);
        for _ in 0..RATE.size {
            assert_eq!(buckets.take(&"ana", later), Ok(()));
        }
        assert_eq!(buckets.take(&"ana", later), Err(seconds(10)));
    }

    #[test]
    fn success_never_gives_more_than_a_full_bucket() {
        let buckets = Buckets::new(RATE);
        let now = Instant::now();
        buckets.take(&"ana", now).unwrap();
        for _ in 0..5 {
            buckets.give_back(&"ana");
        }
        for _ in 0..RATE.size {
            assert_eq!(buckets.take(&"ana", now), Ok(()));
        }
        assert_eq!(buckets.take(&"ana", now), Err(seconds(10)));
    }

    #[test]
    fn many_keys_do_not_fill_the_memory_or_free_the_worst() {
        let buckets = Buckets::new(RATE);
        let now = Instant::now();
        for _ in 0..RATE.size {
            buckets.take(&0, now).unwrap();
        }
        for key in 1..MAX_KEYS + 500 {
            assert_eq!(buckets.take(&key, now), Ok(()));
        }
        assert_eq!(buckets.lock().len(), MAX_KEYS);
        assert_eq!(buckets.take(&0, now), Err(seconds(10)), "it was forgotten");
        // Full buckets say nothing, so all of them go.
        buckets.take(&(2 * MAX_KEYS), now + seconds(100)).unwrap();
        assert_eq!(buckets.lock().len(), 1);
    }

    #[test]
    fn an_amount_is_taken_whole_or_not_at_all() {
        let buckets = Buckets::new(RATE);
        let now = Instant::now();
        assert_eq!(buckets.take_many(&"ana", 2, now), Ok(()));
        assert_eq!(buckets.take_many(&"ana", 2, now), Err(seconds(10)));
        assert_eq!(buckets.take(&"ana", now), Ok(()), "one was left");
        assert_eq!(buckets.take_many(&"ana", 2, now), Err(seconds(20)));
        assert_eq!(buckets.take_many(&"ana", 0, now), Ok(()));
        // It would never fit, and somebody waits for an answer.
        assert_eq!(buckets.take_many(&"ben", 100, now), Ok(()));
        assert_eq!(buckets.take(&"ben", now), Err(seconds(10)));
        // As much as it took comes back, and not as much as was asked for.
        buckets.give_back_many(&"ben", 100);
        assert_eq!(buckets.take_many(&"ben", 3, now), Ok(()));
        buckets.give_back_many(&"ben", 2);
        assert_eq!(buckets.take_many(&"ben", 3, now), Err(seconds(10)));
        assert_eq!(buckets.take_many(&"ben", 2, now), Ok(()));
    }
}
