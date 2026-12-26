//! How many of something are open for each key: an address, or an account.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Counts per key. Clones share them, and a key that has nothing open is forgotten.
#[derive(Debug, Clone)]
pub(crate) struct Shares<K> {
    open: Arc<Mutex<HashMap<K, usize>>>,
}

impl<K> Default for Shares<K> {
    fn default() -> Self {
        Self {
            open: Arc::default(),
        }
    }
}

impl<K: Clone + Eq + Hash> Shares<K> {
    /// Counts one more for each of the keys, or `None` and nothing if one of them has as many already as
    /// is written next to it.
    pub(crate) fn take(&self, wanted: Vec<(K, usize)>) -> Option<Share<K>> {
        let mut open = self.open();
        let is_full = |(key, most): &(K, usize)| open.get(key).is_some_and(|count| count >= most);
        if wanted.iter().any(is_full) {
            return None;
        }
        let keys: Vec<K> = wanted.into_iter().map(|(key, _)| key).collect();
        for key in &keys {
            *open.entry(key.clone()).or_default() += 1;
        }
        drop(open);
        Some(Share {
            keys,
            shares: self.clone(),
        })
    }
}

impl<K> Shares<K> {
    /// Nothing that holds the lock can leave the map half changed, so a panic does not spoil it.
    pub(super) fn open(&self) -> MutexGuard<'_, HashMap<K, usize>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Counts until it is dropped.
#[derive(Debug)]
pub(crate) struct Share<K: Eq + Hash> {
    keys: Vec<K>,
    shares: Shares<K>,
}

impl<K: Eq + Hash> Drop for Share<K> {
    fn drop(&mut self) {
        let mut open = self.shares.open();
        for key in &self.keys {
            if let Some(count) = open.get_mut(key) {
                *count = count.saturating_sub(1);
            }
            if open.get(key) == Some(&0) {
                open.remove(key);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_share_counts_for_all_of_its_keys_or_for_none() {
        let shares = Shares::default();
        let ana = shares.take(vec![("all", 2), ("ana", 1)]).unwrap();
        assert!(shares.take(vec![("all", 2), ("ana", 1)]).is_none());
        // The refusal did not count for `all`.
        let ben = shares.take(vec![("all", 2), ("ben", 1)]).unwrap();
        assert!(shares.take(vec![("all", 2), ("cy", 1)]).is_none());
        drop(ana);
        let _again = shares.take(vec![("all", 2), ("ana", 1)]).unwrap();
        drop(ben);
        assert_eq!(shares.open().len(), 2, "nobody is remembered for nothing");
    }
}
