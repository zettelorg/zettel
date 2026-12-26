//! What several unit tests need.

use std::cell::Cell;
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};

thread_local! {
    static CALLS_UNTIL_PANIC: Cell<Option<u32>> = const { Cell::new(None) };
}

thread_local! {
    static WORDS: Cell<usize> = const { Cell::new(0) };
}

/// Called for each word that is looked at while looking through many.
pub(crate) fn looked_at_a_word() {
    WORDS.set(WORDS.get() + 1);
}

/// How many that were on this thread since the last time.
pub(crate) fn words_looked_at() -> usize {
    WORDS.replace(0)
}

/// Lets the index panic at this thread's next use of it but `calls`.
pub(crate) fn panic_after(calls: u32) {
    CALLS_UNTIL_PANIC.set(Some(calls));
}

/// Takes that back, if it has not happened yet.
pub(crate) fn no_panic() {
    CALLS_UNTIL_PANIC.set(None);
}

/// Called wherever the index is used.
pub(crate) fn trip() {
    match CALLS_UNTIL_PANIC.get() {
        Some(0) => {
            CALLS_UNTIL_PANIC.set(None);
            panic!("as the test wants it");
        }
        Some(calls) => CALLS_UNTIL_PANIC.set(Some(calls - 1)),
        None => {}
    }
}

/// Lets reading files fail after so many times, with the error that the system has this number for.
#[derive(Debug)]
pub(crate) struct ReadsLeft {
    left: AtomicU64,
    error: AtomicU64,
}

impl Default for ReadsLeft {
    fn default() -> Self {
        Self {
            left: AtomicU64::new(u64::MAX),
            error: AtomicU64::new(0),
        }
    }
}

impl ReadsLeft {
    pub(crate) fn set(&self, left: u64, error: i32) {
        self.error
            .store(u64::from(error.unsigned_abs()), Ordering::SeqCst);
        self.left.store(left, Ordering::SeqCst);
    }

    /// Whether reading has failed since.
    pub(crate) fn is_over(&self) -> bool {
        self.left.load(Ordering::SeqCst) == 0
    }

    pub(crate) fn take(&self) -> io::Result<()> {
        let next = |left: u64| Some(left.saturating_sub(1));
        let left = self
            .left
            .try_update(Ordering::SeqCst, Ordering::SeqCst, next);
        if left == Ok(0) {
            let error = i32::try_from(self.error.load(Ordering::SeqCst)).unwrap();
            return Err(io::Error::from_raw_os_error(error));
        }
        Ok(())
    }
}
