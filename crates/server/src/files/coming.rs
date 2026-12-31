//! The files that this server fetches: who has asked for which, and what became of it.
//!
//! **Nobody waits for long** (`patience.rs`). Whoever has waited long enough hears that the file is still coming. The fetch
//! goes on, and the same request, sent again, waits for it.
//!
//! **Equal requests are one fetch**, while it runs and until everybody has heard what became of it. A file often comes after its
//! request was given up and before the next one, and an AI client that waits for a film asks for the small file beside it much
//! later. So a file is known for [`FILE_KEPT`] if somebody was told that it is still coming, whoever else has heard of it
//! meanwhile, or if nobody has. If it came to nothing, the next equal request
//! begins it again **under the same name**, also when whoever sent the first one asks no more. What it stores goes by that
//! name (`put.rs`), so a file that is there is found, and only what is missing is done.
//!
//! All of this is gone when the server stops. The name is that of the request which came first, if it has one, and what goes
//! by it is in the database: that request, sent again, is not made twice then either.
//!
//! There is one [`Coming`] for each of the two things that become of a file: the server puts it on a page and answers with that
//! (`fetch.rs`), or it waits for the text that shows it (`waiting.rs`).

use std::collections::HashMap;
use std::fmt;
use std::hash::Hash;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::watch::{self, Receiver};
use tokio::time::{Instant, timeout_at};
use tokio_util::task::TaskTracker;
use tracing::Instrument as _;
use url::Url;
use zettel_api::{FileName, UploadedFile, UserId, WorkspaceId};
use zettel_db::{CameWith, Scope};

use crate::ApiError;
use crate::app_error::AppError;
use crate::http::turns::{COME_BACK, Room};

/// How long it is known why a fetch came to nothing.
const KEPT: Duration = Duration::from_secs(120);

/// How long a file is known that somebody still has to hear of.
const FILE_KEPT: Duration = Duration::from_hours(1);

/// What somebody asks for, and where it `goes`. Two requests are the same if all of this is.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct Wanted<G> {
    pub(super) user: UserId,
    /// Another one may do something else, and may end sooner.
    pub(super) came_with: CameWith,
    pub(super) workspace: WorkspaceId,
    pub(super) goes: G,
    pub(super) url: Url,
    pub(super) name: Option<FileName>,
}

impl<G> Wanted<G> {
    pub(super) fn by(scope: &Scope, goes: G, (url, name): (Url, Option<FileName>)) -> Self {
        Self {
            user: scope.user_id(),
            came_with: scope.came_with(),
            workspace: scope.workspace_id(),
            goes,
            url,
            name,
        }
    }
}

/// What becomes of a file that was fetched.
pub(super) trait Fetched: Clone + Send + Sync + 'static {
    /// Whether whoever comes now can still have it.
    fn is_there(&self) -> bool;
}

/// It is on its page, and stays there.
impl Fetched for UploadedFile {
    fn is_there(&self) -> bool {
        true
    }
}

/// What became of it, for everybody who waits. Its cause is in the log once.
pub(super) type Told<F> = Result<F, ApiError>;

#[derive(Debug, Clone)]
struct Ended<F> {
    at: Instant,
    told: Told<F>,
}

/// One fetch, for all who ask for it.
#[derive(Debug)]
pub(super) struct Fetch<N, F> {
    /// What it stores goes by this.
    name: N,
    ended: Receiver<Option<Ended<F>>>,
    /// Whether somebody has been told how it ended.
    heard: AtomicBool,
    /// Whether somebody was told that it is still coming. They were promised that the same request finds it.
    promised: AtomicBool,
}

impl<N: Copy, F: Fetched> Fetch<N, F> {
    pub(super) fn name(&self) -> N {
        self.name
    }

    /// Says that the end of it is on its way to somebody. Whoever is cut off before has not said so, and the next one hears it.
    pub(super) fn mark_heard(&self) {
        self.heard.store(true, Ordering::Relaxed);
    }

    fn is_heard(&self) -> bool {
        self.heard.load(Ordering::Relaxed)
    }

    /// Waits for what becomes of it. `None`: it is still coming at that moment, and whoever asked is told so.
    pub(super) async fn told_until(&self, until: Instant) -> Option<Told<F>> {
        let told = timeout_at(until, self.told()).await.ok();
        if told.is_none() {
            self.promised.store(true, Ordering::Relaxed);
        }
        told
    }

    /// Whoever stops waiting ends nothing.
    async fn told(&self) -> Told<F> {
        let mut ended = self.ended.clone();
        match ended.wait_for(Option::is_some).await {
            Ok(ended) => {
                let told = ended.as_ref().map(|it| it.told.clone());
                told.unwrap_or_else(|| Err(ApiError::internal()))
            }
            // It has panicked, or the server is about to end.
            Err(gone) => Err(AppError::Internal(gone.into()).into()),
        }
    }

    fn ended_at(&self) -> Option<Instant> {
        self.ended.borrow().as_ref().map(|it| it.at)
    }

    /// Whether somebody may still come for how it ended.
    fn is_awaited(&self) -> bool {
        self.promised.load(Ordering::Relaxed) || !self.is_heard()
    }

    /// Whether the same request is a new one from now on.
    fn is_over(&self) -> bool {
        match &*self.ended.borrow() {
            Some(Ended { at, told: Ok(file) }) => {
                at.elapsed() >= FILE_KEPT || !self.is_awaited() || !file.is_there()
            }
            Some(Ended { at, told: Err(_) }) => at.elapsed() >= KEPT,
            // Nobody is left who could say how it ended.
            None => self.ended.has_changed().is_err(),
        }
    }

    /// Whether the same request begins it again: it came to nothing, and somebody has heard why.
    fn is_to_begin_again(&self) -> bool {
        let has_failed = matches!(&*self.ended.borrow(), Some(Ended { told: Err(_), .. }));
        has_failed && self.is_heard()
    }
}

/// Those of one kind: what is `W`anted, by which `N`ame it is stored, and the `F`ile that whoever asked gets. Clones share
/// them.
pub(super) struct Coming<W, N, F> {
    /// How many there can be, with those that have ended.
    most: usize,
    fetches: Fetches<W, N, F>,
}

type Fetches<W, N, F> = Arc<Mutex<HashMap<W, Arc<Fetch<N, F>>>>>;

impl<W, N, F> Clone for Coming<W, N, F> {
    fn clone(&self) -> Self {
        Self {
            most: self.most,
            fetches: Arc::clone(&self.fetches),
        }
    }
}

impl<W, N, F> fmt::Debug for Coming<W, N, F> {
    /// Without the addresses, which are for no log.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = f.debug_struct("Coming");
        shown.field("fetches", &self.fetches().len());
        shown.finish_non_exhaustive()
    }
}

impl<W, N, F> Coming<W, N, F> {
    /// Nothing that holds the lock can leave the map half changed, so a panic does not spoil it.
    fn fetches(&self) -> MutexGuard<'_, HashMap<W, Arc<Fetch<N, F>>>> {
        self.fetches.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Does something at once while nobody else asks for a file, so that whoever does finds either all of it done or nothing.
    pub(super) fn while_nobody_asks<T>(&self, then: impl FnOnce() -> T) -> T {
        let _nobody = self.fetches();
        then()
    }

    /// How many wait for an answer.
    pub(super) fn waiting(&self) -> usize {
        let fetches = self.fetches();
        // One is the map's own.
        fetches.values().map(|it| Arc::strong_count(it) - 1).sum()
    }
}

impl<W, N, F> Coming<W, N, F>
where
    W: Clone + Eq + Hash,
    N: Copy + Send + Sync + 'static,
    F: Fetched,
{
    /// For as many fetches as have a place in this line. A few more can be there for a moment, while those that it refuses go.
    pub(super) fn for_line(Room { running, waiting }: Room) -> Self {
        const REFUSED: usize = 64;
        Self {
            most: running + waiting + REFUSED,
            fetches: Arc::default(),
        }
    }

    /// Finds the fetch that somebody has asked for before, or begins one as a task of `tasks`. `begin` gets the name for what it
    /// stores: `own`, or that of the same fetch which came to nothing. It can refuse a new one.
    pub(super) fn ask<T>(
        &self,
        (wanted, own): (W, N),
        tasks: &TaskTracker,
        begin: impl FnOnce(N) -> Result<T, AppError>,
    ) -> Result<Arc<Fetch<N, F>>, AppError>
    where
        T: Future<Output = Result<F, AppError>> + Send + 'static,
    {
        let mut fetches = self.fetches();
        fetches.retain(|_, fetch| !fetch.is_over());
        let name = match fetches.get(&wanted) {
            Some(fetch) if fetch.is_to_begin_again() => fetch.name(),
            Some(fetch) => return Ok(Arc::clone(fetch)),
            None => own,
        };
        if fetches.len() >= self.most {
            forget_the_oldest(&mut fetches)?;
        }
        // On the heap from here on: a task moves what it is given more than once before it runs.
        let work = Box::pin(begin(name)?);
        let (tell, ended) = watch::channel(None);
        let fetch = Arc::new(Fetch {
            name,
            ended,
            heard: AtomicBool::new(false),
            promised: AtomicBool::new(false),
        });
        fetches.insert(wanted, Arc::clone(&fetch));
        drop(fetches);
        let work = async move {
            let told = work.await.map_err(ApiError::from);
            let at = Instant::now();
            tell.send_replace(Some(Ended { at, told }));
        };
        // What goes wrong is in the log with the name of the request that began it.
        tasks.spawn(work.in_current_span());
        Ok(fetch)
    }
}

/// Makes room for another one. None that still runs goes.
fn forget_the_oldest<W: Clone + Eq + Hash, N: Copy, F: Fetched>(
    fetches: &mut HashMap<W, Arc<Fetch<N, F>>>,
) -> Result<(), AppError> {
    let ended = fetches
        .iter()
        .filter_map(|(wanted, fetch)| Some((fetch.ended_at()?, wanted)));
    let oldest = ended.min_by_key(|(at, _)| *at);
    let oldest = oldest.map(|(_, wanted)| wanted.clone());
    let oldest = oldest.ok_or(AppError::RateLimited { wait: COME_BACK })?;
    fetches.remove(&oldest);
    Ok(())
}

#[cfg(test)]
#[path = "coming_tests.rs"]
mod tests;
