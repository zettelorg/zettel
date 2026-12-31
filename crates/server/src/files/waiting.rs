//! Files that the server has fetched for a text which is not written yet.
//!
//! They are on no page, so they are nowhere but here, and take room in their workspace meanwhile. One request takes each: the
//! one that writes the text. If that comes to nothing, and nothing was stored for sure, the file is here again for the next
//! one. Nobody sees such a file, so nobody could delete it: one for which nobody asks any more goes, and so does everything here
//! when the server stops. Then the same request has it fetched again.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::time::{Instant, sleep_until};
use tokio_util::sync::CancellationToken;
use zettel_api::StoredFile;
use zettel_db::DbError;
use zettel_db::files::WaitsForPage;

use super::coming::Fetched;
use crate::AppState;

/// How long a file waits after somebody has asked for it. Whoever is told that another one is still coming asks again soon,
/// and meanwhile nobody else can use the room that it takes.
const WAITS: Duration = Duration::from_secs(10 * 60);

/// Where such a file goes: to no page that is known yet, or that would matter. So the text can change until it is written. A
/// request that names an address more than once wants as many files, and this says which of them it is, from 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct ForText(pub(super) usize);

#[derive(Debug)]
enum Place {
    Here {
        file: Arc<WaitsForPage>,
        until: Instant,
    },
    /// Somebody writes a text with it, and gives it back if that comes to nothing.
    Taken { until: Instant },
    /// It has gone, and none comes back.
    Over,
}

impl Place {
    fn here(file: Arc<WaitsForPage>) -> Self {
        let until = Instant::now() + WAITS;
        Self::Here { file, until }
    }
}

/// Where such a file waits. Clones are the same place.
#[derive(Debug, Clone)]
pub(super) struct Waiting(Arc<Mutex<Place>>);

impl Waiting {
    /// Keeps `file` until somebody takes it, or for as long as it may wait.
    pub(super) fn keep(state: &AppState, file: WaitsForPage) -> Self {
        let place = Self(Arc::new(Mutex::new(Place::here(Arc::new(file)))));
        let (kept, stopping) = (place.clone(), state.shutdown().clone());
        // What waits for the last sockets when the server stops waits for this too: the room is given back before the end.
        state
            .sockets()
            .spawn(async move { kept.until_over(&stopping).await });
        place
    }

    async fn until_over(&self, stopping: &CancellationToken) {
        while let Some(until) = self.stays_until() {
            let time_is_up = stopping.run_until_cancelled(sleep_until(until)).await;
            if time_is_up.is_none() {
                break;
            }
        }
        *self.place() = Place::Over;
    }

    /// `None`: it goes now. One that is taken has its place for as long as if it were here, because it may come back.
    fn stays_until(&self) -> Option<Instant> {
        match *self.place() {
            Place::Here { until, .. } | Place::Taken { until } => {
                (until > Instant::now()).then_some(until)
            }
            Place::Over => None,
        }
    }

    /// Somebody has asked for it, and may not get it yet, because another file of theirs is still coming.
    pub(super) fn is_asked_for(&self) {
        if let Place::Here { until, .. } = &mut *self.place() {
            *until = Instant::now() + WAITS;
        }
    }

    /// The file, for whoever asks first.
    pub(super) fn take(&self) -> Option<Taken> {
        let mut place = self.place();
        let (file, until) = match &*place {
            Place::Here { file, until } => (Arc::clone(file), *until),
            Place::Taken { .. } | Place::Over => return None,
        };
        *place = Place::Taken { until };
        Some(Taken {
            file,
            from: Some(self.clone()),
        })
    }

    fn give_back(&self, file: Arc<WaitsForPage>) {
        let mut place = self.place();
        match *place {
            Place::Taken { .. } => *place = Place::here(file),
            // It goes when this ends.
            Place::Here { .. } | Place::Over => {}
        }
    }

    /// Nothing that holds the lock can leave it half changed, so a panic does not spoil it.
    fn place(&self) -> MutexGuard<'_, Place> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Fetched for Waiting {
    fn is_there(&self) -> bool {
        matches!(*self.place(), Place::Here { .. })
    }
}

/// A file in the hands of the request that writes its text. Dropped, it goes back to where it waited, if it did.
#[derive(Debug)]
pub(super) struct Taken {
    file: Arc<WaitsForPage>,
    from: Option<Waiting>,
}

impl Taken {
    /// One that its sender has sent itself, who can send it again.
    pub(super) fn of_its_sender(file: WaitsForPage) -> Self {
        Self {
            file: Arc::new(file),
            from: None,
        }
    }

    pub(super) fn file(&self) -> &StoredFile {
        self.file.file()
    }

    /// For whoever stores it: see [`stored_by`].
    pub(super) fn waits(&self) -> Arc<WaitsForPage> {
        Arc::clone(&self.file)
    }
}

impl Drop for Taken {
    fn drop(&mut self) {
        if let Some(from) = &self.from {
            from.give_back(Arc::clone(&self.file));
        }
    }
}

/// Waits for `storing`, which puts all of `files` on a page. They go back only if nothing was stored for sure: when nobody
/// waits for the end of it, nobody knows what became of them.
pub(super) async fn stored_by<T>(
    mut files: Vec<Taken>,
    storing: impl Future<Output = Result<T, DbError>>,
) -> Result<T, DbError> {
    let from: Vec<_> = files.iter_mut().map(|it| it.from.take()).collect();
    let stored = storing.await;
    if stored.as_ref().is_err_and(DbError::has_stored_nothing) {
        for (file, from) in files.iter_mut().zip(from) {
            file.from = from;
        }
    }
    stored
}

#[cfg(test)]
#[path = "waiting_tests.rs"]
mod tests;
