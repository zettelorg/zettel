//! Pages that an index still has on the access list that they were on before.
//!
//! What somebody can read is a set of lists. A page that is moved or restricted gets another list in the
//! database at once, and in an index only when that is written again. Until then the index would count the
//! words of that page for people who cannot open it any more. So whoever searches leaves these pages out.
//!
//! They are noted where a commit is announced, before the answer to whoever made the change goes out. So a
//! search that begins after that answer knows them, however far behind the index is.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use zettel_api::{PageId, WorkspaceId};

use crate::{Committed, Db, PageSet, WorkspaceSignal};

/// How many moves are noted for one workspace since its index was compared: several of the largest changes that
/// there can be. With more than that it is only known that there are some.
const MOST: usize = if cfg!(test) { 5 } else { 200_000 };

/// A moment in the order of all announcements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Mark(u64);

/// Which pages an index may have on another list than the database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Moved {
    /// These and no others.
    Pages(HashSet<PageId>),
    /// Any of them. The index has to be compared with the database before somebody searches.
    Unknown,
}

/// The pages of all workspaces that somebody follows. Clones share them.
#[derive(Debug, Clone, Default)]
pub(crate) struct Moves(Arc<Mutex<Noted>>);

#[derive(Debug, Default)]
struct Noted {
    announced: u64,
    workspaces: HashMap<WorkspaceId, InWorkspace>,
}

#[derive(Debug, Default)]
struct InWorkspace {
    pages: HashMap<PageId, Mark>,
    /// How many were noted since the pages were all known.
    count: usize,
    /// Since when nobody knows which pages there are besides.
    unknown: Option<Mark>,
}

impl InWorkspace {
    fn forget_which(&mut self, at: Mark) {
        *self = Self {
            unknown: Some(at),
            ..Self::default()
        };
    }

    fn note(&mut self, signal: &WorkspaceSignal, at: Mark) {
        let page_ids = match signal {
            WorkspaceSignal::Pages(PageSet::Disappeared { page_ids, .. }) => page_ids,
            WorkspaceSignal::Pages(PageSet::Changed {
                before,
                after,
                page_ids,
            }) if before != after => page_ids,
            // A page that appears was in no index, or is noted already since it disappeared.
            WorkspaceSignal::Pages(PageSet::Changed { .. } | PageSet::Appeared { .. })
            | WorkspaceSignal::WorkspaceChanged
            | WorkspaceSignal::WorkspaceDeleted
            | WorkspaceSignal::MembersChanged
            | WorkspaceSignal::AccessChanged(_)
            | WorkspaceSignal::SpacesChanged(_)
            | WorkspaceSignal::BodyProjected(_)
            | WorkspaceSignal::FavoritesChanged(_)
            | WorkspaceSignal::TagsChanged(_)
            | WorkspaceSignal::TokenEnded(_) => return,
        };
        self.count += page_ids.len();
        if self.count > MOST {
            return self.forget_which(at);
        }
        self.pages.extend(page_ids.iter().map(|page| (*page, at)));
    }
}

impl Moves {
    /// Nothing that holds the lock can leave the map half changed, so a panic does not spoil it.
    fn noted(&self) -> MutexGuard<'_, Noted> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Notes what a commit has moved. Call it before anybody is told of the commit.
    pub(crate) fn note(&self, committed: &Committed) {
        let mut noted = self.noted();
        noted.announced += 1;
        let at = Mark(noted.announced);
        match committed {
            Committed::Account(_) => {}
            Committed::Resync => {
                let workspaces = noted.workspaces.values_mut();
                workspaces.for_each(|workspace| workspace.forget_which(at));
            }
            Committed::Workspace { id, signals } => {
                let Some(workspace) = noted.workspaces.get_mut(id) else {
                    return;
                };
                signals.iter().for_each(|it| workspace.note(it, at));
            }
        }
    }
}

impl Db {
    /// Begins to note which pages of a workspace are moved, for an index of it that is about to be compared.
    /// Which ones were moved before is unknown.
    pub fn follow_moves(&self, workspace: WorkspaceId) {
        let mut noted = self.hub.moves.noted();
        let at = Mark(noted.announced);
        let workspace = noted.workspaces.entry(workspace).or_default();
        workspace.forget_which(at);
    }

    /// Notes nothing any more. Whoever asks is told that nothing is known.
    pub fn unfollow_moves(&self, workspace: WorkspaceId) {
        self.hub.moves.noted().workspaces.remove(&workspace);
    }

    /// The pages of a workspace to leave out of a search. Ask after [`Db::readable_lists`] and before you look
    /// into the index: then no page counts for somebody who could never read it.
    #[must_use]
    pub fn moved(&self, workspace: WorkspaceId) -> Moved {
        let noted = self.hub.moves.noted();
        let known = noted.workspaces.get(&workspace);
        let known = known.filter(|it| it.unknown.is_none());
        known.map_or(Moved::Unknown, |it| {
            Moved::Pages(it.pages.keys().copied().collect())
        })
    }

    /// Whether [`Db::moved`] knows them.
    #[must_use]
    pub fn knows_moves(&self, workspace: WorkspaceId) -> bool {
        let noted = self.hub.moves.noted();
        let known = noted.workspaces.get(&workspace);
        known.is_some_and(|it| it.unknown.is_none())
    }

    /// Now. Whoever reads the database after this reads everything that was announced before.
    #[must_use]
    pub fn mark(&self) -> Mark {
        Mark(self.hub.moves.noted().announced)
    }

    /// The index has these pages now as they were read from the database after `read`.
    pub fn have_settled(&self, workspace: WorkspaceId, pages: &[PageId], read: Mark) {
        let mut noted = self.hub.moves.noted();
        let Some(workspace) = noted.workspaces.get_mut(&workspace) else {
            return;
        };
        for page in pages {
            if workspace.pages.get(page).is_some_and(|at| *at <= read) {
                workspace.pages.remove(page);
            }
        }
        if workspace.pages.is_empty() {
            // A table that once held a hundred thousand would keep its size.
            workspace.pages = HashMap::new();
            workspace.count = 0;
        }
    }

    /// The index was compared with the database after `read`, and differs in these pages and in no others.
    pub fn have_compared(&self, workspace: WorkspaceId, differ: &[PageId], read: Mark) {
        let mut noted = self.hub.moves.noted();
        let Some(workspace) = noted.workspaces.get_mut(&workspace) else {
            return;
        };
        if workspace.unknown.is_some_and(|since| since > read) {
            return;
        }
        workspace.unknown = None;
        workspace.pages.retain(|_, at| *at > read);
        for page in differ {
            workspace.pages.entry(*page).or_insert(read);
        }
    }
}

#[cfg(test)]
#[path = "moves_tests.rs"]
mod tests;
