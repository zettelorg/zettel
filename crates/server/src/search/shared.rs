//! What everybody has who works on the indexes of this server.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::{OnceCell, Semaphore};
use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use zettel_api::{UserId, WorkspaceId};
use zettel_db::{Db, in_time};

use super::desk::Desk;
use super::keeper;
use super::place::Folder;
use super::room::WritersRoom;
use crate::http::fair::{FairLine, Size};
use crate::http::turns::Room;
use crate::{Cpu, CpuPanic, Lane};

/// How many workspaces are read at the same time, one batch each.
const TURNS: usize = 2;
/// More indexes than this are not kept open when nobody uses them.
const OPEN: usize = 64;

/// How long things are kept that nobody uses.
#[derive(Debug, Clone, Copy)]
pub(super) struct Patience {
    /// A writer that has nothing to write.
    pub(super) writer: Duration,
    /// An index that nobody searches or changes.
    pub(super) index: Duration,
    /// The same when there are too many.
    pub(super) crowded: Duration,
    /// How long after a change a search of whoever has made it still waits for it.
    pub(super) own: Duration,
    /// How long to wait after something failed for the first time, the second time, and from then on.
    pub(super) again: [Duration; 3],
}

pub(super) const PATIENCE: Patience = Patience {
    writer: Duration::from_secs(30),
    index: Duration::from_mins(10),
    crowded: Duration::from_secs(5),
    own: Duration::from_millis(1_500),
    again: [
        Duration::from_secs(1),
        Duration::from_secs(5),
        Duration::from_secs(30),
    ],
};

/// How many search at the same time, for everybody and for each. Whoever has more under way than fit in the line
/// is told to come back.
const LINE: Size = Size {
    in_all: Room {
        running: 8,
        waiting: 200,
    },
    for_each: Room {
        running: 4,
        waiting: 16,
    },
    around: &[],
    crowd: 200,
};

#[derive(Debug)]
pub(super) struct Shared {
    pub(super) db: Db,
    pub(super) cpu: Cpu,
    pub(super) turns: Semaphore,
    /// For whoever writes.
    pub(super) room: WritersRoom,
    pub(super) patience: Patience,
    pub(super) line: FairLine<UserId>,
    /// Where the folder should be. `None`: indexes live in memory, and are gone with the server.
    cache: Option<PathBuf>,
    /// The folder, once somebody has taken it or found that it cannot be had.
    folder: OnceCell<Option<Folder>>,
    desks: Mutex<HashMap<WorkspaceId, Arc<Desk>>>,
    pub(super) tasks: TaskTracker,
    pub(super) stop: CancellationToken,
}

impl Shared {
    pub(super) fn new(
        db: Db,
        cpu: Cpu,
        room: WritersRoom,
        (cache, patience): (Option<PathBuf>, Patience),
    ) -> Self {
        Self {
            db,
            cpu,
            turns: Semaphore::new(TURNS),
            room,
            patience,
            line: FairLine::new(LINE),
            cache,
            folder: OnceCell::new(),
            desks: Mutex::default(),
            tasks: TaskTracker::new(),
            stop: CancellationToken::new(),
        }
    }

    /// Does something with the files of an index, when it is its turn. Whoever stops the search waits for it, even if
    /// nobody else does any more: until then another server must not have the folder.
    pub(super) async fn index_work<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, CpuPanic> {
        let counted = self.tasks.token();
        let work = move || {
            let done = work();
            drop(counted);
            done
        };
        self.cpu.run(Lane::Index, work).await
    }

    /// The folder of the indexes. `None` if they live in memory. Waits for a server that still has it.
    pub(super) async fn folder(&self) -> Option<&Folder> {
        let folder = self.folder.get_or_init(async || {
            let cache = self.cache.clone()?;
            let place = cache.display().to_string();
            // Once, and in one line: whoever runs the server looks for it at the start.
            match self.take_folder(cache).await {
                Ok(folder) => {
                    tracing::info!(%place, "the search indexes are kept in a folder");
                    Some(folder)
                }
                Err(error) => {
                    let error = format!("{error:#}");
                    tracing::error!(
                        %place,
                        %error,
                        "the search indexes live in memory, and are made anew at each start: \
                         ZETTEL_CACHE_DIR is no folder that this server can write to"
                    );
                    None
                }
            }
        });
        folder.await.as_ref()
    }

    /// Takes the folder, and removes what nobody needs. Nobody has an index in there open yet.
    async fn take_folder(&self, cache: PathBuf) -> anyhow::Result<Folder> {
        let folder = Folder::take(cache).await?;
        // Afterwards: a workspace that is new then gets its folder later.
        let workspaces = match in_time(self.db.all_workspaces()).await {
            Ok(workspaces) => workspaces,
            Err(error) => {
                // What nobody needs stays until the next start, and that is all.
                let error = anyhow::Error::from(error);
                tracing::warn!(?error, "search indexes that nobody needs are not removed");
                return Ok(folder);
            }
        };
        spawn_blocking(move || {
            folder.tidy(&workspaces)?;
            Ok(folder)
        })
        .await?
    }

    /// Nothing that holds the lock can leave the map half changed, so a panic does not spoil it.
    pub(super) fn desks(&self) -> MutexGuard<'_, HashMap<WorkspaceId, Arc<Desk>>> {
        self.desks.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The desk of a workspace. If there is none, its index is opened.
    pub(super) fn desk(self: &Arc<Self>, workspace: WorkspaceId) -> Arc<Desk> {
        let mut desks = self.desks();
        if let Some(desk) = desks.get(&workspace).filter(|desk| !desk.is_closed()) {
            return Arc::clone(desk);
        }
        let desk = Arc::new(Desk::new(workspace));
        desks.insert(workspace, Arc::clone(&desk));
        drop(desks);
        let kept = keeper::keep(Arc::clone(self), Arc::clone(&desk));
        self.tasks.spawn(kept);
        desk
    }

    /// Whether indexes that nobody uses have to go sooner.
    pub(super) fn is_crowded(&self) -> bool {
        self.desks().len() > OPEN
    }

    /// Forgets a desk that is closed, unless there is another one by now.
    pub(super) fn forget(&self, desk: &Arc<Desk>) {
        let mut desks = self.desks();
        if desks
            .get(&desk.workspace)
            .is_some_and(|it| Arc::ptr_eq(it, desk))
        {
            desks.remove(&desk.workspace);
        }
    }
}
