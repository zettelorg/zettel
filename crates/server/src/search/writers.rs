//! How many indexes are written at the same time.
//!
//! A writer has a few threads, and joins small files into larger ones while nobody writes. So whoever has one
//! keeps it for a while. When all places are taken and somebody else wants one, whoever has nothing to write
//! gives theirs back, and whoever has a lot does so after each part.

use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use tokio::sync::{AcquireError, Notify, OwnedSemaphorePermit, Semaphore};

/// The places for writers. Clones share them.
#[derive(Debug, Clone)]
pub(super) struct Writers {
    places: Arc<Semaphore>,
    waiting: Arc<AtomicUsize>,
    wanted: Arc<Notify>,
}

/// The right to have a writer, until it is dropped.
#[derive(Debug)]
pub(super) struct Place {
    _place: OwnedSemaphorePermit,
}

impl Writers {
    pub(super) fn new(places: usize) -> Self {
        Self {
            places: Arc::new(Semaphore::new(places)),
            waiting: Arc::default(),
            wanted: Arc::default(),
        }
    }

    /// A place, if there is one now.
    pub(super) fn free(&self) -> Option<Place> {
        let place = Arc::clone(&self.places).try_acquire_owned().ok()?;
        Some(Place { _place: place })
    }

    /// Waits for a place, in the order in which others came. Whoever has one must not wait for another: all who
    /// have one could do that, and none would ever get it.
    pub(super) async fn place(&self) -> Result<Place, AcquireError> {
        if let Some(place) = self.free() {
            return Ok(place);
        }
        let place = Arc::clone(&self.places).acquire_owned();
        let _waiting = Waiting::new(self);
        self.wanted.notify_waiters();
        Ok(Place {
            _place: place.await?,
        })
    }

    /// Whether somebody waits for a place.
    pub(super) fn are_wanted(&self) -> bool {
        self.waiting.load(Ordering::Acquire) > 0
    }

    /// Ready when somebody waits for a place.
    pub(super) async fn wanted(&self) {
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
    fn new(writers: &Writers) -> Self {
        writers.waiting.fetch_add(1, Ordering::AcqRel);
        Self(Arc::clone(&writers.waiting))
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
        let writers = Writers::new(1);
        let resting = writers.place().await.unwrap();
        assert!(timeout(A_MOMENT, writers.wanted()).await.is_err());
        let next = writers.place();
        let give = async {
            writers.wanted().await;
            // Whoever asks later hears it as well.
            writers.wanted().await;
            drop(resting);
        };
        let (next, ()) = tokio::join!(next, give);
        assert!(!writers.are_wanted());
        // One that gives up does not count.
        assert!(timeout(A_MOMENT, writers.place()).await.is_err());
        assert!(!writers.are_wanted());
        drop(next);
        writers.place().await.unwrap();
    }
}
