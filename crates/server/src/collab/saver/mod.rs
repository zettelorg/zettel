//! Saves what waits in all rooms, many pages in one transaction.
//!
//! There is no timer. A save starts when somebody has typed, at once if none is on its way. Otherwise it starts 20 ms
//! after the last one started at the earliest, and does not wait for that to end. With nothing to do this sleeps.

mod out;
mod pace;
mod queue;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::Notify;
use tokio::task::{JoinError, JoinSet};
use tokio_util::sync::CancellationToken;
use zettel_api::{PageId, StorageState};
use zettel_collab::{BatchOutcome, CloseReason, SaveResult};
use zettel_db::body::SaveError;

pub(super) use queue::{Page, RoomId};

use super::BodyStore;
use super::course::Helm;
use super::now;
use pace::Pace;
use queue::{Ended, Lane, Next, Queue, Save};

/// The database ends a save in time by itself: 10 s before the commit, and 10 s for its answer. If it does
/// not, nobody knows what became of it. Shorter than a room waits for the end of a save.
const LIMIT: Duration = Duration::from_secs(25);

/// Where rooms say that they have something to save.
#[derive(Debug, Default)]
pub(super) struct Saver {
    queue: Mutex<Queue>,
    wake: Notify,
}

/// A room that is saved. Dropping it ends that.
#[derive(Debug)]
pub(super) struct SavedRoom {
    saver: Arc<Saver>,
    id: RoomId,
}

impl SavedRoom {
    /// The save slot of this room has a batch.
    pub(super) fn ready(&self) {
        self.saver.lock().ready(self.id);
        self.saver.wake.notify_one();
    }

    /// No save of this room begins any more. One that has begun goes on: see [`Saver::has_ended`].
    pub(super) fn end(&self) {
        self.saver.lock().forget(self.id);
    }
}

impl Drop for SavedRoom {
    fn drop(&mut self) {
        self.end();
    }
}

type Finished = (Save, Answer);

/// What the database said about a save.
enum Answer {
    Ended(Ended),
    /// Another server writes in this database now.
    Replaced,
}

impl Saver {
    /// Waits until no save of this page is on its way, also of a room that is gone.
    pub(super) async fn has_ended(&self, page: PageId) {
        let out = self.lock().out().clone();
        out.is_back(page).await;
    }

    pub(super) fn add(self: &Arc<Self>, id: RoomId, page: Page) -> SavedRoom {
        self.lock().add(id, page);
        SavedRoom {
            saver: Arc::clone(self),
            id,
        }
    }

    /// Nothing that holds the lock can leave the queue half changed, so a panic does not spoil it.
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Goes on until `stop`, which has to come after the last room is closed.
    pub(super) async fn run(
        self: Arc<Self>,
        store: Arc<dyn BodyStore>,
        helm: Arc<Helm>,
        stop: CancellationToken,
    ) {
        let mut course = helm.follow();
        let mut pace = Pace::default();
        let mut running = JoinSet::new();
        loop {
            let may_save = course.borrow_and_update().storage == StorageState::Ok;
            let next = if may_save {
                self.lock().next(now(), pace.next())
            } else {
                Next::Nothing
            };
            let at = match next {
                Next::Start(save) => {
                    if save.lane == Lane::Together {
                        pace.start(save.started);
                    }
                    running.spawn(write(Arc::clone(&store), save));
                    continue;
                }
                Next::At(at) => Some(at),
                Next::Nothing => None,
            };
            tokio::select! {
                () = self.wake.notified() => {}
                Some(finished) = running.join_next() => self.finish(finished, &mut pace, &helm),
                () = super::sleep_until(at) => {}
                // An error would mean that the server is gone, and then this is cancelled.
                _ = course.changed() => {}
                () = stop.cancelled() => return,
            }
        }
    }

    fn finish(&self, finished: Result<Finished, JoinError>, pace: &mut Pace, helm: &Helm) {
        let (save, answer) = match finished {
            Ok(finished) => finished,
            Err(error) => {
                // The rooms take their batches back after a while.
                tracing::error!(%error, "saving pages has a fault");
                return;
            }
        };
        let now = now();
        let ended = match answer {
            Answer::Ended(ended) => ended,
            Answer::Replaced => {
                tracing::error!("another server writes in this database now, so this one stops");
                helm.end(CloseReason::Restarting);
                Ended::All(SaveResult::Failed)
            }
        };
        if matches!(ended, Ended::Each(_)) && save.lane == Lane::Together {
            pace.end(now.saturating_duration_since(save.started));
        }
        let told = self.lock().ended(&save, ended, now);
        for (room, outcome) in told {
            // A room has one batch out at a time, so there is room for its end, unless the room is gone.
            if let Err(error) = room.try_send(outcome) {
                tracing::debug!(%error, "nobody waits for the end of a save");
            }
        }
    }
}

async fn write(store: Arc<dyn BodyStore>, save: Save) -> Finished {
    let batches: Vec<_> = save
        .pages
        .iter()
        .map(|(_, batch)| Arc::clone(batch))
        .collect();
    // In a task of its own: whatever a fault in there does, this save ends, and gives its connection back.
    let mut saving = JoinSet::new();
    saving.spawn(async move { store.save_bodies(batches).await });
    let answer = match tokio::time::timeout(LIMIT, saving.join_next()).await {
        Ok(Some(Ok(answer))) => Ok(answer),
        Ok(Some(Err(fault))) => {
            report(&save, fault.into(), "saving pages has a fault");
            return (save, Answer::Ended(Ended::All(SaveResult::Unclear)));
        }
        Ok(None) => return (save, Answer::Ended(Ended::All(SaveResult::Unclear))),
        Err(late) => Err(late),
    };
    let ended = match answer {
        Ok(Ok(outcomes)) => each(outcomes, save.pages.len()),
        Ok(Err(SaveError::Fenced)) => return (save, Answer::Replaced),
        Ok(Err(SaveError::Failed(error))) => {
            report(
                &save,
                error.into(),
                "pages could not be saved, and are tried again",
            );
            Ended::All(SaveResult::Failed)
        }
        Ok(Err(SaveError::Unclear(error))) => {
            report(&save, error.into(), "nobody knows whether pages were saved");
            Ended::All(SaveResult::Unclear)
        }
        Err(late) => {
            report(&save, late.into(), "a save has not ended");
            Ended::All(SaveResult::Unclear)
        }
    };
    (save, Answer::Ended(ended))
}

/// An answer that does not say something about every page says nothing.
fn each(outcomes: Vec<BatchOutcome>, pages: usize) -> Ended {
    if outcomes.len() == pages {
        Ended::Each(outcomes)
    } else {
        tracing::error!(
            pages,
            outcomes = outcomes.len(),
            "a save has another number of outcomes"
        );
        Ended::All(SaveResult::Unclear)
    }
}

fn report(save: &Save, error: anyhow::Error, what: &str) {
    let first = save.pages.first().map(|(_, batch)| batch.body().page.0);
    tracing::warn!(pages = save.pages.len(), ?first, ?error, "{what}");
}
