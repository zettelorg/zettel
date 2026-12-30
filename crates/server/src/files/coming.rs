//! The files that this server is fetching right now, so that nobody has one of them fetched a second time because the first
//! takes long.
//!
//! A program gives up after a while, an AI client above all, and asks again. The fetch goes on meanwhile, and nobody can see
//! it: the page has the file only at the end. So whoever asks for the very same thing waits with whoever asked first, and
//! hears the same answer.
//!
//! What is here is gone with the fetch that it is about, whatever became of that, so nothing here can be stale: a request that
//! comes later is a new one. A server that stops ends every fetch, and forgets them.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::watch::{self, Receiver, Sender};
use tokio_util::task::TaskTracker;
use url::Url;
use zettel_api::{ApiTokenId, FileName, PageId, UploadedFile, UserId, WorkspaceId};

use super::put::Showing;
use crate::ApiError;
use crate::app_error::AppError;
use crate::http::turns::{COME_BACK, Room};

/// What somebody asks for. Two requests are the same if all of this is.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct Wanted {
    pub(super) user: UserId,
    /// Another one may do something else, and may end sooner.
    pub(super) token: Option<ApiTokenId>,
    pub(super) workspace: WorkspaceId,
    pub(super) page: PageId,
    pub(super) url: Url,
    pub(super) name: Option<FileName>,
    pub(super) showing: Showing,
}

/// What became of it, for everybody who waits. Its cause is in the log once.
type Told = Result<UploadedFile, ApiError>;

/// Clones share it.
#[derive(Clone)]
pub(super) struct Coming {
    /// How many there can be.
    most: usize,
    fetches: Arc<Mutex<HashMap<Wanted, Arc<Sender<Option<Told>>>>>>,
}

impl fmt::Debug for Coming {
    /// Without the addresses, which are for no log.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = f.debug_struct("Coming");
        shown.field("fetches", &self.fetches().len());
        shown.finish_non_exhaustive()
    }
}

/// The answer to somebody, once there is one.
pub(super) enum Asked {
    /// The fetch is theirs.
    First(Answer),
    /// Somebody has asked for the same before.
    Again(Answer),
}

pub(super) struct Answer(Receiver<Option<Told>>);

impl Answer {
    /// Waits for it. Whoever stops waiting ends nothing.
    pub(super) async fn told(mut self) -> Told {
        match self.0.wait_for(Option::is_some).await {
            Ok(told) => (*told).clone().unwrap_or_else(|| Err(ApiError::internal())),
            // The fetch has panicked, or the server is about to end.
            Err(gone) => Err(AppError::Internal(gone.into()).into()),
        }
    }
}

impl Coming {
    /// For as many fetches as have a place in this line. A few more can be there for a moment, while those that it refuses go.
    pub(super) fn for_line(Room { running, waiting }: Room) -> Self {
        const REFUSED: usize = 64;
        Self {
            most: running + waiting + REFUSED,
            fetches: Arc::default(),
        }
    }

    /// Has it fetched by a task of `tasks`, or waits with whoever does. `begin` is asked only for a new one, and can refuse it.
    pub(super) fn ask<F>(
        &self,
        wanted: Wanted,
        tasks: &TaskTracker,
        begin: impl FnOnce() -> Result<F, AppError>,
    ) -> Result<Asked, AppError>
    where
        F: Future<Output = Result<UploadedFile, AppError>> + Send + 'static,
    {
        let mut fetches = self.fetches();
        if let Some(there) = fetches.get(&wanted) {
            return Ok(Asked::Again(Answer(there.subscribe())));
        }
        if fetches.len() >= self.most {
            return Err(AppError::RateLimited { wait: COME_BACK });
        }
        let fetch = begin()?;
        let (tell, told) = watch::channel(None);
        let tell = Arc::new(tell);
        fetches.insert(wanted.clone(), Arc::clone(&tell));
        drop(fetches);
        let entry = Entry {
            coming: self.clone(),
            wanted,
        };
        tasks.spawn(async move {
            let told = fetch.await.map_err(ApiError::from);
            // Whoever has heard of it and asks once more means another one.
            drop(entry);
            tell.send_replace(Some(told));
        });
        Ok(Asked::First(Answer(told)))
    }

    /// How many wait for an answer.
    pub(super) fn waiting(&self) -> usize {
        let fetches = self.fetches();
        fetches.values().map(|it| it.receiver_count()).sum()
    }

    /// Nothing that holds the lock can leave the map half changed, so a panic does not spoil it.
    fn fetches(&self) -> MutexGuard<'_, HashMap<Wanted, Arc<Sender<Option<Told>>>>> {
        self.fetches.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Goes with its fetch, also with one that panics or never begins.
struct Entry {
    coming: Coming,
    wanted: Wanted,
}

impl Drop for Entry {
    fn drop(&mut self) {
        self.coming.fetches().remove(&self.wanted);
    }
}

#[cfg(test)]
#[path = "coming_tests.rs"]
mod tests;
