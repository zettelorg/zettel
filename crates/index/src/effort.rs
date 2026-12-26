//! How much work a search may be.
//!
//! **Security rule: whether a search gives up depends only on pages that the person can read.** A limit in
//! seconds would not: a busy machine, or pages of others, could make the difference. So the entries of
//! readable pages are counted, and the places that are read on them.

use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// The most entries and places of one search, all its steps together. On an idle machine that takes about a
/// second. The heaviest search that was measured, sixteen of the commonest words over 356,000 readable
/// pages, needs a third of it.
pub(crate) const MOST: u64 = 200_000_000;

#[derive(Debug)]
pub(crate) struct Effort {
    spent: AtomicU64,
    /// Set while something is read that was counted before.
    is_free: AtomicBool,
    most: u64,
}

/// The search is too much work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the search is too much work")]
pub(crate) struct Spent;

impl Effort {
    pub(crate) fn new(most: u64) -> Self {
        Self {
            spent: AtomicU64::new(0),
            is_free: AtomicBool::new(false),
            most,
        }
    }

    /// Counts work that was done, and fails if it is too much by now.
    pub(crate) fn spend(&self, count: usize) -> tantivy::Result<()> {
        if self.is_free.load(Ordering::Relaxed) {
            return Ok(());
        }
        let count = u64::try_from(count).unwrap_or(u64::MAX);
        let before = self.spent.fetch_add(count, Ordering::Relaxed);
        if before.saturating_add(count) > self.most {
            return Err(io::Error::other(Spent).into());
        }
        Ok(())
    }

    /// Does work again that was counted already.
    pub(crate) fn again<T>(&self, read: impl FnOnce() -> T) -> T {
        self.is_free.store(true, Ordering::Relaxed);
        let read = read();
        self.is_free.store(false, Ordering::Relaxed);
        read
    }

    pub(crate) fn spent(&self) -> u64 {
        self.spent.load(Ordering::Relaxed)
    }
}
