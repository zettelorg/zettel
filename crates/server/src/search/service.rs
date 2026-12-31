//! The search of this server.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use futures_util::{StreamExt as _, stream};
use zettel_api::WorkspaceId;
use zettel_db::{Db, ReadableLists, in_time};

use super::desk::{Desk, Open, Report};
use super::listen::listen;
use super::room::WritersRoom;
use super::shared::{PATIENCE, Patience, Shared};
use crate::app_error::AppError;
use crate::collab::Jobs;
use crate::{Collab, Cpu};

/// How many workspaces are gone through at the same time at the start.
const AT_THE_START: usize = 4;

/// The search indexes of all workspaces. Clones share them.
///
/// Nothing happens before somebody searches, or before [`Search::begin`].
#[derive(Debug, Clone)]
pub struct Search {
    pub(super) shared: Arc<Shared>,
    /// Set when somebody listens to what is committed.
    listens: Arc<OnceLock<()>>,
}

impl Search {
    /// With indexes in `cache`, a folder that nobody else can look into. The memory to write them is part of what
    /// `collab` has for all jobs.
    #[must_use]
    pub fn new(db: Db, cpu: Cpu, cache: PathBuf, collab: &Collab) -> Self {
        Self::with(db, cpu, collab.jobs(), (Some(cache), PATIENCE))
    }

    /// The same on a server without pages that people have open, where nobody else needs the memory.
    #[must_use]
    pub fn alone(db: Db, cpu: Cpu, cache: PathBuf) -> Self {
        Self::with(db, cpu, None, (Some(cache), PATIENCE))
    }

    /// With indexes in memory, which are gone with the server.
    #[must_use]
    pub fn in_memory(db: Db, cpu: Cpu) -> Self {
        Self::with(db, cpu, None, (None, PATIENCE))
    }

    pub(super) fn with(
        db: Db,
        cpu: Cpu,
        memory: Option<Jobs>,
        (cache, patience): (Option<PathBuf>, Patience),
    ) -> Self {
        let room = WritersRoom::new(memory);
        Self {
            shared: Arc::new(Shared::new(db, cpu, room, (cache, patience))),
            listens: Arc::default(),
        }
    }

    /// Begins to follow what is committed, and looks after the index of every workspace once: one that is missing
    /// is made, and one that is behind reads what it lacks. Call it when no other server writes any more.
    pub fn begin(&self) {
        self.listen();
        let shared = Arc::clone(&self.shared);
        let go_through = async move {
            // Also if there is no workspace yet: it says where the indexes are.
            shared.folder().await;
            let all = match in_time(shared.db.all_workspaces()).await {
                Ok(all) => all,
                Err(error) => {
                    let error = anyhow::Error::from(error);
                    tracing::warn!(
                        ?error,
                        "search indexes are looked after when somebody needs them"
                    );
                    return;
                }
            };
            let each = stream::iter(all).for_each_concurrent(AT_THE_START, |workspace| {
                let desk = shared.desk(workspace);
                // An error only means that it is closed again.
                async move { desk.whole_or_in_trouble().await.unwrap_or_default() }
            });
            each.await;
        };
        let stop = self.shared.stop.clone();
        self.shared.tasks.spawn(async move {
            let _: Option<()> = stop.run_until_cancelled(go_through).await;
        });
    }

    fn listen(&self) {
        self.listens.get_or_init(|| {
            let commits = self.shared.db.signals();
            let shared = Arc::clone(&self.shared);
            self.shared.tasks.spawn(listen(shared, commits));
        });
    }

    /// Stops writing. What an index lacks then is found when it is opened again.
    pub async fn stop(&self) {
        self.shared.stop.cancel();
        self.shared.tasks.close();
        self.shared.tasks.wait().await;
    }

    pub(super) fn desk(&self, workspace: WorkspaceId) -> Arc<Desk> {
        self.listen();
        self.shared.desk(workspace)
    }

    /// The index of a workspace, to search in. See [`Desk::open`].
    pub(super) async fn open(
        &self,
        workspace: WorkspaceId,
        lists: &ReadableLists,
    ) -> Result<(Arc<Desk>, Open), AppError> {
        while !self.shared.stop.is_cancelled() {
            let desk = self.desk(workspace);
            // It may be closed at this very moment. Then there is another one.
            if let Ok(open) = desk.open(&self.shared.db, lists).await {
                return open.map(|open| (desk, open)).ok_or_else(no_index);
            }
        }
        Err(stopping())
    }

    pub(super) async fn report(&self, workspace: WorkspaceId) -> Result<Report, AppError> {
        while !self.shared.stop.is_cancelled() {
            if let Ok(report) = self.desk(workspace).report(&self.shared.db).await {
                return report.ok_or_else(no_index);
            }
        }
        Err(stopping())
    }
}

/// Its keeper has logged why.
fn no_index() -> AppError {
    let why = "the search index cannot be read or written, and is tried again";
    AppError::SearchUnavailable(anyhow::anyhow!(why))
}

fn stopping() -> AppError {
    AppError::SearchUnavailable(anyhow::anyhow!("the server stops"))
}
