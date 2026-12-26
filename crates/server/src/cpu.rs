//! Work for the processor that takes longer than a moment, away from the threads that serve requests.
//!
//! Each kind of work has a lane with a number of places of its own, so that an import, or an index that is
//! built anew, never makes somebody wait who opens a page. Hashing passwords has a queue of its own: see
//! [`PasswordHasher`](crate::auth::PasswordHasher).

use std::num::NonZero;
use std::sync::Arc;
use std::thread::available_parallelism;

use tokio::sync::Semaphore;
use tokio::task::{JoinError, spawn_blocking};

/// Who waits for the work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lane {
    /// Somebody at a browser, or a program that has asked for something.
    Interactive,
    /// Nobody: what is made from a page after it was edited.
    Settle,
    /// Nobody: the search index, which can take many seconds when it is made anew.
    Index,
    /// Somebody who has gone to do something else: an import.
    Bulk,
}

/// The processor. Clones share its places.
#[derive(Debug, Clone)]
pub struct Cpu {
    interactive: Arc<Semaphore>,
    settle: Arc<Semaphore>,
    index: Arc<Semaphore>,
    bulk: Arc<Semaphore>,
}

/// The work panicked. The panic itself is on stderr already.
#[derive(Debug, thiserror::Error)]
#[error("work on the processor failed")]
pub struct CpuPanic(#[source] anyhow::Error);

impl From<JoinError> for CpuPanic {
    fn from(error: JoinError) -> Self {
        Self(error.into())
    }
}

impl Default for Cpu {
    fn default() -> Self {
        Self::with_cores(available_parallelism().map_or(1, NonZero::get))
    }
}

impl Cpu {
    /// For a machine with this many cores.
    #[must_use]
    pub fn with_cores(cores: usize) -> Self {
        let places = |count| Arc::new(Semaphore::new(count));
        Self {
            interactive: places(cores.clamp(1, 8)),
            settle: places((cores / 4).max(1)),
            index: places(1),
            bulk: places(1),
        }
    }

    fn lane(&self, lane: Lane) -> &Arc<Semaphore> {
        match lane {
            Lane::Interactive => &self.interactive,
            Lane::Settle => &self.settle,
            Lane::Index => &self.index,
            Lane::Bulk => &self.bulk,
        }
    }

    /// Waits for a place in `lane`, and does `work` there. Hold neither a lock nor a connection to the
    /// database meanwhile.
    ///
    /// Work that has begun goes on when nobody waits for it any more, and keeps its place until it is done.
    ///
    /// # Errors
    ///
    /// Fails if `work` panics.
    pub async fn run<T, F>(&self, lane: Lane, work: F) -> Result<T, CpuPanic>
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
    {
        let place = Arc::clone(self.lane(lane)).acquire_owned().await;
        let place = place.map_err(|closed| CpuPanic(closed.into()))?;
        let done = spawn_blocking(move || {
            let done = work();
            drop(place);
            done
        });
        Ok(done.await?)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::sync_channel;
    use std::time::Duration;

    use tokio::time::timeout;

    use super::*;

    const A_MOMENT: Duration = Duration::from_millis(50);

    #[tokio::test]
    async fn a_panic_is_an_error_and_gives_its_place_back() {
        let cpu = Cpu::with_cores(1);
        for _ in 0..3 {
            let failed = cpu.run(Lane::Bulk, || panic!("a bug")).await;
            assert!(failed.is_err());
        }
        assert_eq!(cpu.run(Lane::Bulk, || 7).await.unwrap(), 7);
    }

    #[tokio::test]
    async fn a_full_lane_keeps_nobody_waiting_in_another() {
        let cpu = Cpu::with_cores(1);
        let lanes = [Lane::Interactive, Lane::Settle, Lane::Index, Lane::Bulk];
        for busy in lanes {
            let (finish, finished) = sync_channel::<()>(1);
            let work = cpu.run(busy, move || finished.recv().ok());
            let mut work = Box::pin(work);
            assert!(timeout(A_MOMENT, &mut work).await.is_err());
            for other in lanes {
                let waits = timeout(A_MOMENT, cpu.run(other, || ())).await.is_err();
                assert_eq!(waits, other == busy, "{other:?} beside {busy:?}");
            }
            finish.send(()).unwrap();
            work.await.unwrap();
        }
    }

    #[tokio::test]
    async fn whoever_stops_waiting_takes_no_place() {
        let cpu = Cpu::with_cores(1);
        let (finish, finished) = sync_channel::<()>(1);
        // Given up while it runs: it goes on, and its place is taken until it is done.
        let work = cpu.run(Lane::Index, move || finished.recv().ok());
        assert!(timeout(A_MOMENT, work).await.is_err());
        // Given up before it runs.
        let never = cpu.run(Lane::Index, || panic!("nobody waits for this"));
        assert!(timeout(A_MOMENT, never).await.is_err());
        finish.send(()).unwrap();
        cpu.run(Lane::Index, || ()).await.unwrap();
    }

    #[test]
    fn every_lane_has_a_place_on_the_smallest_machine_and_a_large_one_has_a_limit() {
        for (cores, interactive, settle) in [(1, 1, 1), (4, 4, 1), (16, 8, 4)] {
            let cpu = Cpu::with_cores(cores);
            assert_eq!(cpu.interactive.available_permits(), interactive);
            assert_eq!(cpu.settle.available_permits(), settle);
            assert_eq!(cpu.index.available_permits(), 1);
            assert_eq!(cpu.bulk.available_permits(), 1);
        }
    }
}
