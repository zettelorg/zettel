//! How often somebody may look through all open pages for one that could go.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use crate::collab::now;

/// Between two looks, so many times as long as one takes.
const PAUSE: u32 = 9;

/// With ten thousand pages, a look takes a millisecond, and thousands can wait for memory at the same time. All of
/// them together may take a tenth of one processor for it.
#[derive(Debug, Default)]
pub(in crate::collab) struct Looking(Mutex<Option<Instant>>);

/// Somebody looks, until this is dropped.
#[derive(Debug)]
pub(in crate::collab) struct Look<'a> {
    not_before: MutexGuard<'a, Option<Instant>>,
    since: Instant,
}

impl Looking {
    /// `None` if somebody else does it, or just has.
    pub(in crate::collab) fn begin(&self) -> Option<Look<'_>> {
        let not_before = match self.0.try_lock() {
            Ok(not_before) => not_before,
            Err(std::sync::TryLockError::Poisoned(poisoned)) => PoisonError::into_inner(poisoned),
            Err(std::sync::TryLockError::WouldBlock) => return None,
        };
        let since = now();
        let may_look = not_before.is_none_or(|at| at <= since);
        may_look.then_some(Look { not_before, since })
    }
}

impl Drop for Look<'_> {
    fn drop(&mut self) {
        let now = now();
        let took = now.saturating_duration_since(self.since);
        *self.not_before = Some(now + took * PAUSE);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn looking_takes_a_tenth_of_the_time() {
        let looking = Looking::default();
        let look = looking.begin().unwrap();
        assert!(looking.begin().is_none(), "two at once");
        tokio::time::advance(Duration::from_millis(10)).await;
        drop(look);
        tokio::time::advance(Duration::from_millis(80)).await;
        assert!(looking.begin().is_none(), "too soon");
        tokio::time::advance(Duration::from_millis(10)).await;
        assert!(looking.begin().is_some());
    }
}
