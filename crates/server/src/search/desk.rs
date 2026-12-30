//! What searches and the one who writes know in common about the index of a workspace.
//!
//! Searches read the index that is here, and leave out the pages that have moved since (`zettel_db::search`).
//! The keeper (`keeper.rs`) is the only one who puts an index here and takes one away.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::pin::pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::Notify;
use tokio::time::Instant;
use zettel_api::{AccessListId, PageId, Timestamp, WorkspaceId};
use zettel_db::search::Moved;
use zettel_db::{Db, ReadableLists};
use zettel_index::Index;

/// How long pages wait for others that change at about the same time.
const TOGETHER: Duration = Duration::from_millis(250);
/// How many pages are read at once.
pub(super) const BATCH: usize = 500;
/// How many changed pages are remembered. With more than that the whole index is compared, which finds them too.
const MOST: usize = 10_000;

/// The index of one workspace, while somebody uses it.
#[derive(Debug)]
pub(super) struct Desk {
    pub(super) workspace: WorkspaceId,
    state: Mutex<State>,
    /// Something is here that somebody may wait for.
    changed: Notify,
    /// The keeper has something to do.
    work: Notify,
}

#[derive(Debug)]
struct State {
    index: Option<Arc<Index>>,
    standing: Standing,
    changes: Changes,
    rebuild: Rebuild,
    used: Instant,
    written: Option<Timestamp>,
    /// Something went wrong the last time, and is tried again.
    is_in_trouble: bool,
    /// `false`: there is no index that is of any use, and nobody knows when there will be.
    can_search: bool,
    /// A search made the program panic in this index, and a new one was asked for.
    is_doubted: bool,
    /// Nobody looks after it any more. Whoever has it gets another one.
    is_closed: bool,
}

/// Whether the index has every page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Standing {
    /// But for those of the last moment.
    Whole,
    Behind {
        progress: Progress,
        /// Where something is missing. That is nobody's business who can read none of these.
        lists: Arc<HashSet<AccessListId>>,
    },
}

impl Standing {
    /// Before anybody has looked.
    fn unknown() -> Self {
        Self::Behind {
            progress: Progress { done: 0, all: 1 },
            lists: Arc::default(),
        }
    }

    /// Whether somebody may miss a page who can read these lists.
    pub(super) fn is_behind_for(&self, readable: &ReadableLists) -> bool {
        match self {
            Self::Whole => false,
            Self::Behind { lists, .. } => lists.iter().any(|list| readable.level(*list).is_some()),
        }
    }
}

/// How far something is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Progress {
    pub(super) done: usize,
    pub(super) all: usize,
}

/// Whether the index is made anew while it is still used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Rebuild {
    No,
    Wanted,
    Running(Progress),
}

/// What the index does not have yet.
#[derive(Debug, Default)]
struct Changes {
    pages: HashSet<PageId>,
    /// Pages that searches wait for, and how many do. They wait for no others.
    hurried: HashMap<PageId, usize>,
    last: Turn,
    /// When the first of these came.
    since: Option<Instant>,
    /// Nobody knows which pages changed.
    is_unsure: bool,
    /// The index was found to be damaged.
    is_damaged: bool,
    /// The workspace is gone.
    is_deleted: bool,
}

/// Whose pages were read last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Turn {
    /// Those that a search waited for.
    Hurried,
    #[default]
    Others,
}

impl Changes {
    /// The pages to read now, which are nobody's afterwards. Those that a search waits for go at once, and by
    /// themselves: whoever waits for them would have to wait for what others have changed too.
    ///
    /// The others have waited for them once when they are due, and go next. Somebody who changes something and searches
    /// for it all the time would otherwise keep them out for as long as that goes on, and nobody would be told.
    fn next_batch(&mut self) -> Option<Job> {
        let is_due = self.since?.elapsed() >= TOGETHER || self.pages.len() >= BATCH;
        let hurried = self.hurried.keys().filter(|it| self.pages.contains(*it));
        let hurried: Vec<PageId> = hurried.take(BATCH).copied().collect();
        let others: Vec<PageId> = if is_due && (hurried.is_empty() || self.last == Turn::Hurried) {
            let others = self.pages.iter();
            let others = others.filter(|it| !self.hurried.contains_key(*it));
            others.take(BATCH).copied().collect()
        } else {
            Vec::new()
        };
        let (batch, turn) = match (others.is_empty(), hurried.is_empty()) {
            (false, _) => (others, Turn::Others),
            (true, false) => (hurried, Turn::Hurried),
            (true, true) => return None,
        };
        self.last = turn;
        for page in &batch {
            self.pages.remove(page);
        }
        if self.pages.is_empty() {
            self.since = None;
        }
        Some(match turn {
            Turn::Hurried => Job::Hurry(batch),
            Turn::Others => Job::Read(batch),
        })
    }
}

/// For as long as this is there, these pages are read as soon as somebody notes them.
#[derive(Debug)]
pub(super) struct Hurried {
    desk: Arc<Desk>,
    pages: HashSet<PageId>,
}

impl Drop for Hurried {
    fn drop(&mut self) {
        let hurried = &mut self.desk.state().changes.hurried;
        for page in &self.pages {
            if let Entry::Occupied(mut count) = hurried.entry(*page) {
                *count.get_mut() -= 1;
                if *count.get() == 0 {
                    count.remove();
                }
            }
        }
    }
}

/// An index to search in.
#[derive(Debug, Clone)]
pub(super) struct Open {
    pub(super) index: Arc<Index>,
    /// These are where whoever searches cannot read them any more.
    pub(super) moved: HashSet<PageId>,
    pub(super) standing: Standing,
}

/// What an admin is shown.
#[derive(Debug, Clone)]
pub(super) struct Report {
    pub(super) index: Arc<Index>,
    pub(super) standing: Standing,
    pub(super) rebuild: Rebuild,
    pub(super) written: Option<Timestamp>,
}

/// What the keeper has to do next.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Job {
    /// Remove the index, and end.
    Remove,
    /// Throw the index away, and begin with an empty one.
    Replace,
    Compare,
    Rebuild,
    Read(Vec<PageId>),
    /// The same with pages that a search waits for. Whatever else is left has to get on as well.
    Hurry(Vec<PageId>),
}

/// Why nobody waits for the desk any longer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Closed;

impl State {
    fn is_whole(&self) -> bool {
        self.index.is_some() && self.standing == Standing::Whole
    }
}

impl Desk {
    pub(super) fn new(workspace: WorkspaceId) -> Self {
        Self {
            workspace,
            state: Mutex::new(State {
                index: None,
                standing: Standing::unknown(),
                changes: Changes::default(),
                rebuild: Rebuild::No,
                used: Instant::now(),
                written: None,
                is_in_trouble: false,
                can_search: true,
                is_doubted: false,
                is_closed: false,
            }),
            changed: Notify::new(),
            work: Notify::new(),
        }
    }

    /// Nothing that holds the lock can leave the state half changed, so a panic does not spoil it.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits until `look` finds something.
    async fn wait_for<T>(&self, look: impl Fn(&mut State) -> Option<T>) -> Result<T, Closed> {
        loop {
            let mut changed = pin!(self.changed.notified());
            // From here on nothing is missed.
            changed.as_mut().enable();
            {
                let mut state = self.state();
                if state.is_closed {
                    return Err(Closed);
                }
                state.used = Instant::now();
                if let Some(found) = look(&mut state) {
                    return Ok(found);
                }
            }
            changed.await;
        }
    }

    /// Waits for an index that somebody can search in who can read `lists`. Read these before: then no page counts
    /// for them that they could never read.
    ///
    /// `None` if nobody can search now.
    pub(super) async fn open(
        &self,
        db: &Db,
        lists: &ReadableLists,
    ) -> Result<Option<Open>, Closed> {
        self.wait_for(|state| {
            if !state.can_search {
                return Some(None);
            }
            let index = Arc::clone(state.index.as_ref()?);
            match db.moved(self.workspace, lists) {
                Moved::Pages(moved) => Some(Some(Open {
                    index,
                    moved,
                    standing: state.standing.clone(),
                })),
                // The keeper compares, or has heard that it has to.
                Moved::Unknown => None,
            }
        })
        .await
    }

    /// Waits until nobody can search, which may never be. If this is closed, the next one has to say it.
    pub(super) async fn no_search(&self) {
        let none = self.wait_for(|state| (!state.can_search).then_some(()));
        if none.await == Err(Closed) {
            std::future::pending().await
        }
    }

    /// `None` if nobody can search now.
    pub(super) async fn report(&self, db: &Db) -> Result<Option<Report>, Closed> {
        self.wait_for(|state| {
            if !state.can_search {
                return Some(None);
            }
            let index = state.index.as_ref();
            Some(Some(Report {
                // Before it is compared, what it has says little.
                index: Arc::clone(index.filter(|_| db.knows_moves(self.workspace))?),
                standing: state.standing.clone(),
                rebuild: state.rebuild,
                written: state.written,
            }))
        })
        .await
    }

    /// Waits until the index has every page. Only for tests: it may never have.
    #[cfg(test)]
    pub(super) async fn whole(&self) -> Result<(), Closed> {
        self.wait_for(|state| state.is_whole().then_some(())).await
    }

    /// Waits until the index has every page, or something went wrong and is tried again later.
    pub(super) async fn whole_or_in_trouble(&self) -> Result<(), Closed> {
        self.wait_for(|state| (state.is_whole() || state.is_in_trouble).then_some(()))
            .await
    }

    /// Something went wrong and is tried again, or that is over. And whether anybody can search meanwhile.
    pub(super) fn is_in_trouble(&self, is_so: bool, can_search: bool) {
        let mut state = self.state();
        (state.is_in_trouble, state.can_search) = (is_so, can_search);
        drop(state);
        self.changed.notify_waiters();
    }

    /// Notes pages that changed, for the keeper. Fails if nobody looks after this any more.
    pub(super) fn note(&self, pages: impl IntoIterator<Item = PageId>) -> Result<(), Closed> {
        let mut state = self.state();
        if state.is_closed {
            return Err(Closed);
        }
        state.used = Instant::now();
        let changes = &mut state.changes;
        changes.pages.extend(pages);
        if changes.pages.len() > MOST {
            changes.pages = HashSet::new();
            changes.is_unsure = true;
        }
        if !changes.pages.is_empty() {
            changes.since.get_or_insert_with(Instant::now);
        }
        drop(state);
        self.work.notify_one();
        Ok(())
    }

    /// Has these pages read before others and at once, also if they are noted only later. A search calls this for
    /// what whoever searches has changed themselves.
    pub(super) fn hurry(self: &Arc<Self>, pages: HashSet<PageId>) -> Hurried {
        let mut state = self.state();
        for page in &pages {
            *state.changes.hurried.entry(*page).or_default() += 1;
        }
        drop(state);
        self.work.notify_one();
        Hurried {
            desk: Arc::clone(self),
            pages,
        }
    }

    /// Something changed, and nobody knows what.
    pub(super) fn is_unsure(&self) {
        self.state().changes.is_unsure = true;
        self.work.notify_one();
    }

    /// The workspace is gone, and so is what is in it.
    pub(super) fn is_deleted(&self) {
        self.state().changes.is_deleted = true;
        self.work.notify_one();
    }

    pub(super) fn is_to_go(&self) -> bool {
        self.state().changes.is_deleted
    }

    /// A search has found that `index` is damaged. Nobody else searches in it.
    pub(super) fn is_damaged(&self, index: &Arc<Index>) {
        let mut state = self.state();
        // It may have another one by now.
        if state
            .index
            .as_ref()
            .is_some_and(|it| Arc::ptr_eq(it, index))
        {
            state.index = None;
            state.changes.is_damaged = true;
            drop(state);
            self.work.notify_one();
        }
    }

    /// A search made the program panic. That may be the index or the search, so the index goes on, and another one is
    /// made beside it, once: whoever searches for that again must not keep the server busy with it.
    pub(super) fn is_doubted(&self, index: &Arc<Index>) {
        let mut state = self.state();
        let is_this_one = state
            .index
            .as_ref()
            .is_some_and(|it| Arc::ptr_eq(it, index));
        if is_this_one && !std::mem::replace(&mut state.is_doubted, true) {
            drop(state);
            self.ask_for_rebuild();
        }
    }

    /// Asks for a new index, unless it is being made already.
    pub(super) fn ask_for_rebuild(&self) {
        let mut state = self.state();
        if state.rebuild == Rebuild::No {
            state.rebuild = Rebuild::Wanted;
            drop(state);
            self.work.notify_one();
        }
    }

    /// What there is to do, if anything. Changed pages wait a moment for others, and are nobody's any more
    /// afterwards: whoever takes them and fails [`gives them back`](Self::note).
    pub(super) fn take(&self) -> Option<Job> {
        let mut state = self.state();
        if state.changes.is_deleted {
            return Some(Job::Remove);
        }
        if std::mem::take(&mut state.changes.is_damaged) {
            return Some(Job::Replace);
        }
        if std::mem::take(&mut state.changes.is_unsure) {
            return Some(Job::Compare);
        }
        if state.rebuild == Rebuild::Wanted {
            return Some(Job::Rebuild);
        }
        state.changes.next_batch()
    }

    /// Waits until there may be something to [`take`](Self::take).
    pub(super) async fn work(&self) {
        let due = self.state().changes.since.map(|since| since + TOGETHER);
        match due {
            Some(due) => {
                tokio::select! {
                    () = tokio::time::sleep_until(due) => {}
                    () = self.work.notified() => {}
                }
            }
            None => self.work.notified().await,
        }
    }

    /// Lets everybody search in `index`, or in none. Whatever was found to be wrong was in the one before.
    pub(super) fn put(&self, index: Option<Arc<Index>>) {
        let mut state = self.state();
        state.index = index;
        state.changes.is_damaged = false;
        drop(state);
        self.changed.notify_waiters();
    }

    /// Something else that a search waits for has changed.
    pub(super) fn tell(&self) {
        self.changed.notify_waiters();
    }

    /// How many pages somebody waits for.
    #[cfg(test)]
    pub(super) fn hurried(&self) -> usize {
        self.state().changes.hurried.len()
    }

    #[cfg(test)]
    pub(super) fn standing(&self) -> Standing {
        self.state().standing.clone()
    }

    pub(super) fn stands(&self, standing: Standing) {
        self.state().standing = standing;
        self.changed.notify_waiters();
    }

    pub(super) fn rebuilds(&self, rebuild: Rebuild) {
        self.state().rebuild = rebuild;
    }

    pub(super) fn is_written(&self, at: Timestamp) {
        self.state().written = Some(at);
    }

    /// How long nobody has searched or changed anything here.
    pub(super) fn idle(&self) -> Duration {
        self.state().used.elapsed()
    }

    /// Closes it, unless something came in between. Whoever waits is told.
    pub(super) fn close(&self) -> bool {
        let mut state = self.state();
        let changes = &state.changes;
        let is_free = changes.pages.is_empty()
            && !changes.is_unsure
            && !changes.is_damaged
            && !changes.is_deleted
            && state.rebuild == Rebuild::No;
        if is_free {
            state.is_closed = true;
            state.index = None;
        }
        drop(state);
        self.changed.notify_waiters();
        is_free
    }

    /// Closes it whatever there is to do: the workspace is gone, or the server stops.
    pub(super) fn abandon(&self) {
        let mut state = self.state();
        state.is_closed = true;
        state.index = None;
        drop(state);
        self.changed.notify_waiters();
        self.work.notify_one();
    }

    pub(super) fn is_closed(&self) -> bool {
        self.state().is_closed
    }
}

#[cfg(test)]
#[path = "desk_tests.rs"]
mod tests;
