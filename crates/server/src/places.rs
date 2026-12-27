//! Places that are given to whoever asks, in the order in which they came.
//!
//! Whoever may keep a place for longer than needed can hear that somebody waits, and give it back.

use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use tokio::sync::{AcquireError, Notify, OwnedSemaphorePermit, Semaphore};

/// Clones share them.
#[derive(Debug, Clone)]
pub(crate) struct Places {
    free: Arc<Semaphore>,
    waiting: Arc<AtomicUsize>,
    wanted: Arc<Notify>,
}

impl Places {
    pub(crate) fn new(count: usize) -> Self {
        Self {
            free: Arc::new(Semaphore::new(count)),
            waiting: Arc::default(),
            wanted: Arc::default(),
        }
    }

    /// So many places, if they are there now.
    pub(crate) fn take_free(&self, count: u32) -> Option<OwnedSemaphorePermit> {
        Arc::clone(&self.free).try_acquire_many_owned(count).ok()
    }

    /// Waits for so many places. Whoever has some must not wait for more: all who have some could do that, and none
    /// would ever get them.
    pub(crate) async fn take(&self, count: u32) -> Result<OwnedSemaphorePermit, AcquireError> {
        if let Some(places) = self.take_free(count) {
            return Ok(places);
        }
        let places = Arc::clone(&self.free).acquire_many_owned(count);
        let _waiting = Waiting::new(self);
        self.wanted.notify_waiters();
        places.await
    }

    /// Whether somebody waits.
    pub(crate) fn are_wanted(&self) -> bool {
        self.waiting.load(Ordering::Acquire) > 0
    }

    /// Ready when somebody waits.
    pub(crate) async fn wanted(&self) {
        let mut wanted = pin!(self.wanted.notified());
        // From here on nothing is missed.
        wanted.as_mut().enable();
        if !self.are_wanted() {
            wanted.await;
        }
    }
}

/// Counts until it is dropped, also if whoever waits gives up.
struct Waiting(Arc<AtomicUsize>);

impl Waiting {
    fn new(places: &Places) -> Self {
        places.waiting.fetch_add(1, Ordering::AcqRel);
        Self(Arc::clone(&places.waiting))
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::time::timeout;

    use super::*;

    const A_MOMENT: Duration = Duration::from_millis(1);

    #[tokio::test(start_paused = true)]
    async fn whoever_rests_hears_that_somebody_waits() {
        let places = Places::new(3);
        let resting = places.take(2).await.unwrap();
        assert!(timeout(A_MOMENT, places.wanted()).await.is_err());
        assert!(places.take_free(2).is_none() && places.take_free(1).is_some());
        let next = places.take(2);
        let give = async {
            places.wanted().await;
            // Whoever asks later hears it as well.
            places.wanted().await;
            drop(resting);
        };
        let (next, ()) = tokio::join!(next, give);
        assert!(!places.are_wanted());
        // One that gives up does not count.
        assert!(timeout(A_MOMENT, places.take(2)).await.is_err());
        assert!(!places.are_wanted());
        drop(next);
        assert!(places.take(3).await.is_ok());
    }
}
