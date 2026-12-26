//! An index that is being written: comparing it with the database, and reading pages into it.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use tokio::runtime::Handle;
use tokio::sync::AcquireError;
use tokio::task::spawn_blocking;
use tokio_util::task::task_tracker::TaskTrackerToken;
use zettel_api::{AccessListId, PageId, WorkspaceId};
use zettel_db::DbError;
use zettel_db::search::{Mark, PageToIndex, PagesToIndex, SearchVersion};
use zettel_index::{Broken, Index, Tag, Version, Writer};

use super::desk::BATCH;
use super::shared::Shared;
use super::writers::Place;
use crate::CpuPanic;

/// Why nothing came of it this time.
#[derive(Debug, thiserror::Error)]
pub(super) enum Trouble {
    #[error(transparent)]
    Database(#[from] DbError),
    #[error(transparent)]
    Index(#[from] Broken),
    #[error(transparent)]
    Panic(#[from] CpuPanic),
    #[error(transparent)]
    Folder(#[from] anyhow::Error),
    /// Nobody closes the queues, so this never happens.
    #[error(transparent)]
    Queue(#[from] AcquireError),
}

/// An index with whoever writes in it. Nobody else does.
#[derive(Debug)]
pub(super) struct Copy {
    pub(super) index: Arc<Index>,
    workspace: WorkspaceId,
    role: Role,
    /// The lock is only there to lend it to a thread.
    writer: Option<Arc<Mutex<Held>>>,
    /// Pages to read, the last one first.
    pub(super) backlog: Vec<PageId>,
    /// What was read and is not stored yet, with the moment before it was read.
    unstored: Vec<(Vec<PageId>, Mark)>,
}

/// Who searches in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    Everybody,
    /// Nobody yet: it will take the place of another one.
    Nobody,
}

/// A writer in its place. Dropping one waits until it has ended, which can take seconds: it is only done on
/// threads that may wait, and before anybody else writes where it did.
#[derive(Debug)]
struct Held {
    writer: Writer,
    place: Place,
    /// Whoever stops the search waits for this one as well.
    counted: TaskTrackerToken,
}

/// Nobody writes in the index that everybody searches in. Whoever wants to give its folder to another one has to
/// show this.
#[derive(Debug)]
pub(super) struct Ended(());

/// In what an index differs from the database.
#[derive(Debug)]
pub(super) struct Difference {
    /// Whatever was announced after this may be missing.
    pub(super) since: Mark,
    /// Pages that the index has in another state, each with the list that it is on now. `None`: it is gone.
    pub(super) other: Vec<(PageId, Option<AccessListId>)>,
    /// Pages that it does not have.
    pub(super) new: Vec<PageId>,
}

/// Whether what is read is stored at once, for everybody to find.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Store {
    Now,
    /// With what comes next. Storing takes longer than reading a few pages.
    Later,
}

impl Copy {
    pub(super) fn new(index: Arc<Index>, workspace: WorkspaceId, role: Role) -> Self {
        Self {
            index,
            workspace,
            role,
            writer: None,
            backlog: Vec::new(),
            unstored: Vec::new(),
        }
    }

    /// Compares every page.
    pub(super) async fn compare(&self, shared: &Shared) -> Result<Difference, Trouble> {
        let since = shared.db.mark();
        let index = Arc::clone(&self.index);
        let known = shared.index_work(move || {
            let versions = index.versions()?;
            let versions = versions.into_iter().map(|(page, Version(v))| (page, v));
            Ok::<HashMap<_, _>, Broken>(versions.collect())
        });
        let mut known = known.await??;
        let (mut other, mut new) = (Vec::new(), Vec::new());
        let mut after = None;
        loop {
            // In parts, so that no connection is taken for long.
            let part = shared.db.search_versions(self.workspace, after).await?;
            let Some((last, ..)) = part.last() else {
                break;
            };
            after = Some(*last);
            for (page, SearchVersion(version), list) in part {
                match known.remove(&page) {
                    Some(known) if known == version => {}
                    Some(_) => other.push((page, Some(list))),
                    None => new.push(page),
                }
            }
        }
        other.extend(known.into_keys().map(|page| (page, None)));
        Ok(Difference { since, other, new })
    }

    /// Reads pages as they are now. Those that did not fit in one go are in the backlog afterwards.
    ///
    /// Whatever fails, call [`give_back`](Self::give_back) then: some of it may not be stored. `beside` is the other
    /// index of this workspace. It lets go of its writer if there is no second one.
    pub(super) async fn read(
        &mut self,
        shared: &Shared,
        pages: Vec<PageId>,
        store: Store,
        beside: Option<&mut Self>,
    ) -> Result<(), Trouble> {
        let mark = shared.db.mark();
        self.unstored.push((pages.clone(), mark));
        // Before the turn: whoever waits for a place must not keep those who have one from their turn.
        let held = self.writer(shared, beside).await?;
        // One batch each, in the order in which they came: so nobody waits for all of a large workspace.
        let turn = shared.turns.acquire().await?;
        let read = shared.db.pages_to_index(self.workspace, &pages).await?;
        let PagesToIndex { pages, gone, left } = read;
        if !left.is_empty() {
            let left_out: HashSet<PageId> = left.iter().copied().collect();
            if let Some((read, _)) = self.unstored.last_mut() {
                read.retain(|page| !left_out.contains(page));
            }
            self.backlog.extend(left);
        }
        let written = shared.index_work(move || {
            let mut held = held.lock().unwrap_or_else(PoisonError::into_inner);
            write(&mut held.writer, &pages, &gone)?;
            match store {
                Store::Now => held.writer.commit(),
                Store::Later => Ok(()),
            }
        });
        written.await??;
        drop(turn);
        if store == Store::Now {
            self.settle(shared);
        }
        Ok(())
    }

    async fn writer(
        &mut self,
        shared: &Shared,
        beside: Option<&mut Self>,
    ) -> Result<Arc<Mutex<Held>>, Trouble> {
        if let Some(held) = &self.writer {
            return Ok(Arc::clone(held));
        }
        let place = match shared.writers.free() {
            Some(place) => place,
            None => {
                if let Some(beside) = beside {
                    beside.close_writer(shared).await?;
                }
                shared.writers.place().await?
            }
        };
        let (index, counted) = (Arc::clone(&self.index), shared.tasks.token());
        let held = shared.index_work(move || {
            Ok::<Held, Broken>(Held {
                writer: index.writer()?,
                place,
                counted,
            })
        });
        let held = Arc::new(Mutex::new(held.await??));
        self.writer = Some(Arc::clone(&held));
        Ok(held)
    }

    /// Everything that was read can be found now.
    fn settle(&mut self, shared: &Shared) {
        let stored = std::mem::take(&mut self.unstored);
        if self.role == Role::Nobody {
            return;
        }
        for (pages, mark) in stored {
            shared.db.have_settled(self.workspace, &pages, mark);
        }
    }

    /// After a failure: gives up the writer, and returns what was read and may not be stored.
    pub(super) async fn give_back(&mut self) -> Vec<PageId> {
        self.end_writer().await;
        let unstored = std::mem::take(&mut self.unstored).into_iter();
        unstored.flat_map(|(pages, _)| pages).collect()
    }

    /// Drops the writer and waits until it has ended. Before that nobody may touch the folder: a writer that ends
    /// writes its lists once more, over those of whatever index is there by then.
    pub(super) async fn end_writer(&mut self) -> Ended {
        if let Some(held) = self.writer.take() {
            // An error would only mean that it panicked.
            let _ = spawn_blocking(move || drop(held)).await;
        }
        Ended(())
    }

    /// The next pages of the backlog, and whether to store them with all before.
    pub(super) fn next_batch(&mut self) -> Option<(Vec<PageId>, Store)> {
        /// So many batches are stored together.
        const STORED: usize = 10;
        if self.backlog.is_empty() {
            return None;
        }
        let batch = self
            .backlog
            .split_off(self.backlog.len().saturating_sub(BATCH));
        let is_due = self.backlog.is_empty() || self.unstored.len() + 1 >= STORED;
        Some((batch, if is_due { Store::Now } else { Store::Later }))
    }

    pub(super) fn has_writer(&self) -> bool {
        self.writer.is_some()
    }

    /// Stores what was read, lets go of the writer, and waits until the files are in order.
    pub(super) async fn close_writer(&mut self, shared: &Shared) -> Result<(), Trouble> {
        let held = self.writer.take().and_then(Arc::into_inner);
        let Some(held) = held else {
            return Ok(());
        };
        let held = held.into_inner().unwrap_or_else(PoisonError::into_inner);
        let is_stored = self.unstored.is_empty();
        // Not in a lane: it only waits for the threads of the index, and there are no more of these than places.
        let closed = spawn_blocking(move || {
            let Held {
                mut writer,
                place,
                counted,
            } = held;
            let stored = if is_stored { Ok(()) } else { writer.commit() };
            let closed = stored.and(writer.close());
            drop((place, counted));
            closed
        });
        closed.await.map_err(CpuPanic::from)??;
        self.settle(shared);
        Ok(())
    }
}

#[cfg(test)]
impl Ended {
    /// For a folder in which nobody ever wrote.
    pub(super) fn never_began() -> Self {
        Self(())
    }
}

impl Drop for Copy {
    /// When the server stops, or a keeper is given up. Otherwise [`Copy::end_writer`] comes first.
    fn drop(&mut self) {
        if let Some(held) = self.writer.take()
            && let Ok(runtime) = Handle::try_current()
        {
            runtime.spawn_blocking(move || drop(held));
        }
    }
}

fn write(writer: &mut Writer, pages: &[PageToIndex], gone: &[PageId]) -> Result<(), Broken> {
    for page in gone {
        writer.remove(*page)?;
    }
    for page in pages {
        let tags: Vec<Tag> = page.tags.iter().map(|tag| Tag(tag.0)).collect();
        let body: Vec<_> = page.text.lines().collect();
        writer.put(&zettel_index::Page {
            id: page.id,
            version: Version(page.version.0),
            list: page.list,
            space: page.space,
            author: page.author,
            tags: &tags,
            edited: page.edited.into(),
            created: page.created.into(),
            title: &page.title,
            names: &page.names,
            body: &body,
        })?;
    }
    Ok(())
}
