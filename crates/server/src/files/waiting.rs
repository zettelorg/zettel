//! Files that the server has fetched for a page which is not made yet.
//!
//! No page can have them, so they are nowhere but here, and take room in their workspace meanwhile. One request takes each: the
//! one that makes the page. If that comes to nothing before it asks the database, the file is here again for the next one.
//! Nobody sees such a file, so nobody could delete it: whatever is not taken in time goes, and so does everything here when the
//! server stops. Then the same request has it fetched again.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio_util::sync::CancellationToken;
use zettel_api::StoredFile;
use zettel_db::files::WaitsForPage;

use super::coming::Fetched;
use crate::AppState;

/// How long a file waits for its page. Whoever is told that one is still coming asks again soon, and meanwhile nobody else can
/// use the room that it takes.
const WAITS: Duration = Duration::from_secs(10 * 60);

/// Where such a file goes: to a page that has no id yet. So files with the same address are the same for all pages that somebody
/// makes, and the text of one can change until it is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct ForNewPage;

#[derive(Debug)]
enum Place {
    Here(Arc<WaitsForPage>),
    /// Somebody is making a page with it.
    Taken,
    /// It has gone, and none comes back.
    Over,
}

/// Where such a file waits. Clones are the same place.
#[derive(Debug, Clone)]
pub(super) struct Waiting(Arc<Mutex<Place>>);

impl Waiting {
    /// Keeps `file` until somebody takes it, or for as long as it may wait.
    pub(super) fn keep(state: &AppState, file: WaitsForPage) -> Self {
        let place = Self(Arc::new(Mutex::new(Place::Here(Arc::new(file)))));
        let (kept, stopping) = (place.clone(), state.shutdown().clone());
        // What waits for the last sockets when the server stops waits for this too: the room is given back before the end.
        state
            .sockets()
            .spawn(async move { kept.until_over(&stopping).await });
        place
    }

    async fn until_over(&self, stopping: &CancellationToken) {
        let _time_is_up = stopping
            .run_until_cancelled(tokio::time::sleep(WAITS))
            .await;
        *self.place() = Place::Over;
    }

    /// The file, for whoever asks first.
    pub(super) fn take(&self) -> Option<Taken> {
        let mut place = self.place();
        match std::mem::replace(&mut *place, Place::Taken) {
            Place::Here(file) => Some(Taken {
                file,
                from: Some(self.clone()),
            }),
            other @ (Place::Taken | Place::Over) => {
                *place = other;
                None
            }
        }
    }

    fn give_back(&self, file: Arc<WaitsForPage>) {
        let mut place = self.place();
        match *place {
            Place::Taken => *place = Place::Here(file),
            // It goes when this ends.
            Place::Here(_) | Place::Over => {}
        }
    }

    /// Nothing that holds the lock can leave it half changed, so a panic does not spoil it.
    fn place(&self) -> MutexGuard<'_, Place> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Fetched for Waiting {
    fn is_there(&self) -> bool {
        matches!(*self.place(), Place::Here(_))
    }
}

/// A file in the hands of the request that makes its page. Dropped, it goes back to where it waited, if it did.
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

    /// For the transaction that makes the page. It does not come back after that: nobody may know what became of it.
    pub(super) fn for_good(mut self) -> Arc<WaitsForPage> {
        self.from = None;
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

#[cfg(test)]
#[path = "waiting_tests.rs"]
mod tests;
