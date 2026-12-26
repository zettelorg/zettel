//! An index that is being written: comparing it with the database, and reading pages into it.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use tokio::runtime::Handle;
use tokio::sync::AcquireError;
use tokio::task::spawn_blocking;
use zettel_api::{PageId, WorkspaceId};
use zettel_db::DbError;
use zettel_db::search::{Mark, PageToIndex, PagesToIndex, SearchVersion};
use zettel_index::{Broken, Index, Tag, Version, Writer};

use super::desk::BATCH;
use super::shared::Shared;
use super::writers::Place;
use crate::{CpuPanic, Lane};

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
    Folder(#[from] std::io::Error),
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

/// A writer in its place. Dropping one can take a while: do it where that is allowed.
#[derive(Debug)]
struct Held {
    writer: Writer,
    place: Place,
}

/// In what an index differs from the database.
#[derive(Debug)]
pub(super) struct Difference {
    /// Whatever was announced after this may be missing.
    pub(super) since: Mark,
    /// Pages that the index has in another state, or that are gone.
    pub(super) other: Vec<PageId>,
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
        let known = shared.cpu.run(Lane::Index, move || {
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
            let Some((last, _)) = part.last() else {
                break;
            };
            after = Some(*last);
            for (page, SearchVersion(version)) in part {
                match known.remove(&page) {
                    Some(known) if known == version => {}
                    Some(_) => other.push(page),
                    None => new.push(page),
                }
            }
        }
        other.extend(known.into_keys());
        Ok(Difference { since, other, new })
    }

    /// Reads pages as they are now. Those that did not fit in one go are in the backlog afterwards.
    ///
    /// Whatever fails, call [`give_back`](Self::give_back) then: some of it may not be stored.
    pub(super) async fn read(
        &mut self,
        shared: &Shared,
        pages: Vec<PageId>,
        store: Store,
    ) -> Result<(), Trouble> {
        let mark = shared.db.mark();
        self.unstored.push((pages.clone(), mark));
        // Before the turn: whoever waits for a place must not keep those who have one from their turn.
        let held = self.writer(shared).await?;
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
        let written = shared.cpu.run(Lane::Index, move || {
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

    async fn writer(&mut self, shared: &Shared) -> Result<Arc<Mutex<Held>>, Trouble> {
        if let Some(held) = &self.writer {
            return Ok(Arc::clone(held));
        }
        let place = shared.writers.place().await?;
        let index = Arc::clone(&self.index);
        let held = shared.cpu.run(Lane::Index, move || {
            Ok::<Held, Broken>(Held {
                writer: index.writer()?,
                place,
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
    pub(super) fn give_back(&mut self) -> Vec<PageId> {
        self.drop_writer();
        let unstored = std::mem::take(&mut self.unstored).into_iter();
        unstored.flat_map(|(pages, _)| pages).collect()
    }

    /// Not on a thread that serves requests: a writer waits for its own threads. If there is no other, the
    /// server is ending.
    fn drop_writer(&mut self) {
        if let Some(held) = self.writer.take()
            && let Ok(runtime) = Handle::try_current()
        {
            runtime.spawn_blocking(move || drop(held));
        }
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

    /// Lets go of the writer, and waits until the files are in order.
    pub(super) async fn close_writer(&mut self) -> Result<(), Trouble> {
        let held = self.writer.take().and_then(Arc::into_inner);
        let Some(held) = held else {
            return Ok(());
        };
        let Held { writer, place } = held.into_inner().unwrap_or_else(PoisonError::into_inner);
        // Not in a lane: it only waits for the threads of the index, and there are no more of these than places.
        let closed = spawn_blocking(move || {
            let closed = writer.close();
            drop(place);
            closed
        });
        Ok(closed.await.map_err(CpuPanic::from)??)
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        self.drop_writer();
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
