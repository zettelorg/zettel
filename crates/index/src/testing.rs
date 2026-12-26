//! What several unit tests need.

use std::cell::Cell;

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
