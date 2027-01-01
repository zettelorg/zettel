//! An index that is being written: comparing it with the database, and reading pages into it.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use tokio::runtime::Handle;
use tokio::sync::AcquireError;
use tokio::task::spawn_blocking;
use tokio_util::task::task_tracker::TaskTrackerToken;
use zettel_api::{AccessListId, PageId, WorkspaceId};
use zettel_db::search::{Differs, Mark, PageToIndex, PagesToIndex, SearchVersion};
use zettel_db::{DbError, in_time};
use zettel_index::{Broken, Cause, Coverage, Index, Stored, Tag, Version, Writer};
use zettel_text::Block;

use super::backlog::{Backlog, Listed};
use super::desk::BATCH;
use super::room::{Place, TEXT};
use super::shared::Shared;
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

impl Trouble {
    /// Whether it may be about one of the pages that were just read, and not about the index: something in them made
    /// the program panic.
    fn may_be_a_page(&self) -> bool {
        matches!(
            self,
            Self::Panic(_) | Self::Index(Broken::Damaged(Cause::Panic(_)))
        )
    }
}

/// An index with whoever writes in it. Nobody else does.
#[derive(Debug)]
pub(super) struct Copy {
    pub(super) index: Arc<Index>,
    workspace: WorkspaceId,
    role: Role,
    /// The lock is only there to lend it to a thread.
    writer: Option<Arc<Mutex<Held>>>,
    pub(super) backlog: Backlog,
    /// What was read and is not stored yet, with the moment before it was read.
    unstored: Vec<(Vec<PageId>, Mark)>,
    /// The lists of what came out of the backlog and is not stored yet.
    on_the_way: HashSet<AccessListId>,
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
    /// Pages that the index has in another state.
    pub(super) other: Vec<Differs>,
    /// Pages that it does not have, each with its list.
    pub(super) new: Vec<Listed>,
    /// How many pages it has.
    pub(super) known: usize,
}

impl Difference {
    /// The pages to read, the last one first: those that somebody may miss, and of the others the newest.
    pub(super) fn backlog(&self) -> Backlog {
        let other = self.other.iter().map(|it| (it.page, it.list));
        self.new.iter().copied().chain(other).collect()
    }
}

/// How much of a page is read into the index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Of {
    Whole,
    /// Something in its text cannot be read.
    Title,
    /// Nor can its title. It is only there to be listed, and so that nobody tries again before it changes.
    Nothing,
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
            backlog: Backlog::default(),
            unstored: Vec::new(),
            on_the_way: HashSet::new(),
        }
    }

    /// Compares every page.
    pub(super) async fn compare(&self, shared: &Shared) -> Result<Difference, Trouble> {
        let since = shared.db.mark();
        let index = Arc::clone(&self.index);
        let known = shared.index_work(move || {
            let stored = index.stored()?.into_iter();
            let stored = stored.map(|it: Stored| (it.page, (it.version, it.list)));
            Ok::<HashMap<_, _>, Broken>(stored.collect())
        });
        let mut known = known.await??;
        let count = known.len();
        let (mut other, mut new) = (Vec::new(), Vec::new());
        let mut after = None;
        loop {
            // In parts, so that no connection is taken for long.
            let part = in_time(shared.db.search_versions(self.workspace, after)).await?;
            let Some((last, ..)) = part.last() else {
                break;
            };
            after = Some(*last);
            for (page, SearchVersion(version), list) in part {
                match known.remove(&page) {
                    Some((known, _)) if known == Version(version) => {}
                    Some((_, had)) => other.push(Differs {
                        page,
                        had,
                        list: Some(list),
                    }),
                    None => new.push((page, Some(list))),
                }
            }
        }
        other.extend(known.into_iter().map(|(page, (_, had))| Differs {
            page,
            had,
            list: None,
        }));
        Ok(Difference {
            since,
            other,
            new,
            known: count,
        })
    }

    /// Reads pages as they are now. Those that did not fit in one go are in the backlog afterwards.
    ///
    /// Whatever fails, call [`give_back`](Self::give_back) then: some of it may not be stored. `beside` is the other
    /// index of this workspace. It lets go of its writer if there is no second one.
    ///
    /// If something in a page makes the program panic, that page is left out and the others are read.
    pub(super) async fn read(
        &mut self,
        shared: &Shared,
        pages: Vec<PageId>,
        store: Store,
        mut beside: Option<&mut Self>,
    ) -> Result<(), Trouble> {
        let other = beside.as_deref_mut();
        let read = self.read_once(shared, pages, store, other, Of::Whole).await;
        match read {
            Err(trouble) if trouble.may_be_a_page() => self.read_apart(shared, beside).await,
            read => read,
        }
    }

    /// Finds out which page it was: reads what is not stored again, each time half of it, and stores it at once.
    async fn read_apart(
        &mut self,
        shared: &Shared,
        mut beside: Option<&mut Self>,
    ) -> Result<(), Trouble> {
        let mut left = vec![(self.give_back().await, Of::Whole)];
        while let Some((mut pages, of)) = left.pop() {
            let (other, now) = (beside.as_deref_mut(), Store::Now);
            let read = self.read_once(shared, pages.clone(), now, other, of);
            let Err(trouble) = read.await else {
                continue;
            };
            let less = of.less().filter(|_| trouble.may_be_a_page());
            let Some(less) = less else {
                // It is the index after all, or something else.
                let left = left.into_iter().flat_map(|(pages, _)| pages).collect();
                self.unstored.push((left, shared.db.mark()));
                return Err(trouble);
            };
            self.give_back().await;
            if pages.len() > 1 {
                left.push((pages.split_off(pages.len() / 2), of));
                left.push((pages, of));
            } else {
                left.push((pages, less));
            }
        }
        Ok(())
    }

    async fn read_once(
        &mut self,
        shared: &Shared,
        pages: Vec<PageId>,
        store: Store,
        beside: Option<&mut Self>,
        of: Of,
    ) -> Result<(), Trouble> {
        let mark = shared.db.mark();
        self.unstored.push((pages.clone(), mark));
        // Before the turn: whoever waits for a place must not keep those who have one from their turn.
        let held = self.writer(shared, beside).await?;
        // One batch each, in the order in which they came: so nobody waits for all of a large workspace.
        let turn = shared.turns.acquire().await?;
        let read = shared.db.pages_to_index(self.workspace, &pages, TEXT);
        let read = in_time(read).await?;
        let PagesToIndex { pages, gone, left } = read;
        if !left.is_empty() {
            let left_out: HashSet<PageId> = left.iter().map(|(page, _)| *page).collect();
            if let Some((read, _)) = self.unstored.last_mut() {
                read.retain(|page| !left_out.contains(page));
            }
            let left = left.into_iter().map(|(page, list)| (page, Some(list)));
            self.backlog.extend(left);
        }
        let written = shared.index_work(move || {
            let mut held = held.lock().unwrap_or_else(PoisonError::into_inner);
            write(&mut held.writer, (&pages, of), &gone)?;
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
        let place = match shared.room.free() {
            Some(place) => place,
            None => {
                if let Some(beside) = beside {
                    beside.close_writer(shared).await?;
                }
                shared.room.place().await?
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
        self.on_the_way = HashSet::new();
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

    /// How many pages are missing that nobody has just changed, and on which lists they are.
    pub(super) fn lacks(&self) -> (usize, HashSet<AccessListId>) {
        let unstored = match self.on_the_way.is_empty() {
            true => 0,
            false => self.unstored.iter().map(|(pages, _)| pages.len()).sum(),
        };
        let lists = self.on_the_way.iter().copied().chain(self.backlog.lists());
        (self.backlog.len() + unstored, lists.collect())
    }

    /// The next pages of the backlog, and whether to store them with all before: at once if somebody waits for the
    /// writer.
    pub(super) fn next_batch(&mut self, is_wanted: bool) -> Option<(Vec<PageId>, Store)> {
        /// So many batches are stored together.
        const STORED: usize = 10;
        if self.backlog.is_empty() {
            return None;
        }
        let batch = self.backlog.take(BATCH);
        self.on_the_way
            .extend(batch.iter().filter_map(|(_, list)| *list));
        let batch = batch.into_iter().map(|(page, _)| page).collect();
        let is_due = is_wanted || self.backlog.is_empty() || self.unstored.len() + 1 >= STORED;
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

impl Of {
    /// What can be tried when this could not be read.
    fn less(self) -> Option<Self> {
        match self {
            Self::Whole => Some(Self::Title),
            Self::Title => Some(Self::Nothing),
            Self::Nothing => None,
        }
    }

    /// What is read of a page.
    fn part(self, page: &PageToIndex) -> Part<'_> {
        let tags = page
            .tags
            .iter()
            .map(|(tag, name)| (Tag(tag.0), name.as_str()));
        let whole = Part {
            title: &page.title,
            names: &page.names,
            tags: tags.collect(),
            body: page.text.lines().collect(),
            comments: page.comments.iter().map(String::as_str).collect(),
        };
        match self {
            Self::Whole => whole,
            Self::Title => Part {
                title: whole.title,
                names: whole.names,
                ..Part::default()
            },
            Self::Nothing => Part::default(),
        }
    }
}

/// The words of a page, as far as they are read.
#[derive(Default)]
struct Part<'a> {
    title: &'a str,
    names: &'a [String],
    tags: Vec<(Tag, &'a str)>,
    body: Vec<Block<'a>>,
    comments: Vec<&'a str>,
}

fn write(
    writer: &mut Writer,
    (pages, of): (&[PageToIndex], Of),
    gone: &[PageId],
) -> Result<(), Broken> {
    for page in gone {
        writer.remove(*page)?;
    }
    for page in pages {
        let Part {
            title,
            names,
            tags,
            body,
            comments,
        } = of.part(page);
        #[cfg(test)]
        super::testing::trip(title, &body);
        let to_write = zettel_index::Page {
            id: page.id,
            version: Version(page.version.0),
            list: page.list,
            space: page.space,
            parent: page.parent,
            author: page.author,
            tags: &tags,
            edited: page.edited.into(),
            created: page.created.into(),
            title,
            names,
            body: &body,
            comments: &comments,
            comments_given: if page.has_all_comments {
                Coverage::Whole
            } else {
                Coverage::InPart
            },
        };
        if of == Of::Whole {
            writer.put(&to_write)?;
        } else {
            writer.put_in_part(&to_write)?;
            let (id, version) = (page.id.0, page.version.0);
            // The version is stored with it, so nobody tries again before the page changes, or the index is made anew.
            tracing::error!(%id, %version, read = ?of, "search cannot read a page, and leaves out what it cannot read");
        }
    }
    Ok(())
}
