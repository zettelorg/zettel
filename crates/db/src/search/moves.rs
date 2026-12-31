//! Pages that an index still has on the access list that they were on before.
//!
//! What somebody can read is a set of lists. A page that is moved or restricted gets another list in the
//! database at once, and in an index only when that is written again. Until then the index would count the
//! words of that page for people who cannot open it any more. So whoever searches leaves these pages out.
//!
//! They are noted where a commit is announced, before the answer to whoever made the change goes out. So a
//! search that begins after that answer knows them, however far behind the index is.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use zettel_api::{AccessListId, PageId, WorkspaceId};

use tokio::sync::Notify;

use super::own::Own;
use crate::signal::AskedBy;
use crate::{Committed, Db, PageSet, ReadableLists, WorkspaceSignal};

/// How many moves are noted for one workspace since its index was compared: several of the largest changes that
/// there can be. With more than that it is only known that there are some.
const MOST: usize = if cfg!(test) { 5 } else { 200_000 };

/// A moment in the order of all announcements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Mark(u64);

/// Which pages an index may have on a list that somebody can read, while the database has them where they cannot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Moved {
    /// These and no others.
    Pages(HashSet<PageId>),
    /// Any of them. The index has to be compared with the database before somebody searches.
    Unknown,
}

/// The pages of all workspaces that somebody follows, and what people have just changed. Clones share them.
#[derive(Debug, Clone, Default)]
pub(crate) struct Moves {
    noted: Arc<Mutex<Noted>>,
    /// An index has read something that somebody may wait for.
    pub(super) caught_up: Arc<Notify>,
}

#[derive(Debug, Default)]
pub(super) struct Noted {
    announced: u64,
    workspaces: HashMap<WorkspaceId, InWorkspace>,
    /// Whether an index has it is known by the same marks.
    pub(super) own: Own,
}

/// Where a page is now, since when that is known, and where an index may have it.
#[derive(Debug, Clone)]
struct Place {
    /// `None` if it is in the trash, or gone.
    list: Option<AccessListId>,
    since: Mark,
    /// Nearly always one list. More if it was moved again before an index has read it.
    had: Vec<AccessListId>,
}

/// A page that an index has in another state than the database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Differs {
    pub page: PageId,
    /// The list that the index has it on.
    pub had: AccessListId,
    /// The list that it is on now. `None`: it is in the trash, or gone.
    pub list: Option<AccessListId>,
}

#[derive(Debug, Default)]
struct InWorkspace {
    pages: HashMap<PageId, Place>,
    /// The same pages by the lists on which an index may have them. So whoever searches looks at those on their own
    /// lists only, and it takes them no longer when others move pages that they could never read.
    by_list: HashMap<AccessListId, HashSet<PageId>>,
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
        let (before, list, page_ids) = match signal {
            WorkspaceSignal::Pages(PageSet::Disappeared { before, page_ids }) => {
                (*before, None, page_ids)
            }
            WorkspaceSignal::Pages(PageSet::Appeared { after, page_ids }) => {
                return self.is_back(*after, page_ids, at);
            }
            WorkspaceSignal::Pages(PageSet::Changed {
                before,
                after,
                page_ids,
            }) if before != after => (*before, Some(*after), page_ids),
            WorkspaceSignal::Pages(PageSet::Changed { .. })
            | WorkspaceSignal::WorkspaceChanged
            | WorkspaceSignal::WorkspaceDeleted
            | WorkspaceSignal::MembersChanged
            | WorkspaceSignal::AccessChanged(_)
            | WorkspaceSignal::SpacesChanged(_)
            | WorkspaceSignal::BodyProjected(_)
            | WorkspaceSignal::FavoritesChanged(_)
            | WorkspaceSignal::InboxChanged(_)
            | WorkspaceSignal::TagsChanged(_)
            | WorkspaceSignal::SearchedAnew(_)
            | WorkspaceSignal::SearchedLater(_)
            | WorkspaceSignal::Values { .. }
            | WorkspaceSignal::PropertiesChanged { .. }
            | WorkspaceSignal::TokenEnded(_) => return,
        };
        self.count += page_ids.len();
        if self.count > MOST {
            return self.forget_which(at);
        }
        for page in page_ids {
            let place = self.pages.entry(*page).or_insert_with(|| Place {
                list,
                since: at,
                had: Vec::new(),
            });
            (place.list, place.since) = (list, at);
            self.may_be_on(*page, before);
        }
    }

    /// An index may have this page, which is noted, on this list.
    fn may_be_on(&mut self, page: PageId, list: AccessListId) {
        if let Some(place) = self.pages.get_mut(&page)
            && !place.had.contains(&list)
        {
            place.had.push(list);
            self.by_list.entry(list).or_default().insert(page);
        }
    }

    /// The index has this page as it is now.
    fn settle(&mut self, page: PageId) {
        let had = self.pages.remove(&page).map(|place| place.had);
        for list in had.into_iter().flatten() {
            // An empty set goes, and with it the memory of one that once held a hundred thousand.
            if let Entry::Occupied(mut pages) = self.by_list.entry(list) {
                pages.get_mut().remove(&page);
                if pages.get().is_empty() {
                    pages.remove();
                }
            }
        }
    }

    /// The pages that count for somebody only because the index has them where they were. It looks at nothing else than
    /// what the index may have on their lists.
    fn left_out(&self, lists: &ReadableLists) -> impl Iterator<Item = PageId> {
        let may_be_there = lists.iter().filter_map(|list| self.by_list.get(&list));
        may_be_there.flatten().copied().filter(|page| {
            let now = self.pages.get(page).and_then(|place| place.list);
            now.is_none_or(|list| lists.level(list).is_none())
        })
    }

    /// Pages that come out of the trash. The index still has those that are noted since they went there, and no
    /// others: nor any that is new.
    fn is_back(&mut self, list: AccessListId, pages: &[PageId], at: Mark) {
        for page in pages {
            if let Some(place) = self.pages.get_mut(page) {
                (place.list, place.since) = (Some(list), at);
            }
        }
    }
}

impl Moves {
    /// Nothing that holds the lock can leave the map half changed, so a panic does not spoil it.
    pub(super) fn noted(&self) -> MutexGuard<'_, Noted> {
        self.noted.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Notes what a commit has moved, and what whoever asked for it has changed. Call it before anybody is told of the
    /// commit.
    pub(crate) fn note(&self, committed: &Committed, asked_by: AskedBy) {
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
                noted.own.note(*id, signals, asked_by, at);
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

    /// The pages of a workspace to leave out when somebody searches who can read `lists`. Ask after
    /// [`Db::readable_lists`] and before you look into the index: then no page counts for somebody who could never
    /// read it.
    ///
    /// A page that was moved to another of these lists is not among them. They can read it, and would miss it.
    #[must_use]
    pub fn moved(&self, workspace: WorkspaceId, lists: &ReadableLists) -> Moved {
        let noted = self.hub.moves.noted();
        let known = noted.workspaces.get(&workspace);
        let known = known.filter(|it| it.unknown.is_none());
        known.map_or(Moved::Unknown, |it| {
            Moved::Pages(it.left_out(lists).collect())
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
        noted.own.are_read(workspace, pages, read);
        self.hub.moves.caught_up.notify_waiters();
        let Some(workspace) = noted.workspaces.get_mut(&workspace) else {
            return;
        };
        for page in pages {
            if workspace.pages.get(page).is_some_and(|it| it.since <= read) {
                workspace.settle(*page);
            }
        }
        if workspace.pages.is_empty() {
            // A table that once held a hundred thousand would keep its size.
            workspace.pages = HashMap::new();
            workspace.count = 0;
        }
    }

    /// The index was compared with the database after `read`, and has these pages in another state, and no others.
    ///
    /// Of pages that it does not have at all this says nothing. Before you call it, let everybody know who can read
    /// one that is missing: nobody is waited for any more because of what they had changed before `read`.
    pub fn have_compared(
        &self,
        workspace: WorkspaceId,
        differ: impl IntoIterator<Item = Differs>,
        read: Mark,
    ) {
        let mut noted = self.hub.moves.noted();
        noted.own.is_compared(workspace, read);
        self.hub.moves.caught_up.notify_waiters();
        let Some(workspace) = noted.workspaces.get_mut(&workspace) else {
            return;
        };
        if workspace.unknown.is_some_and(|since| since > read) {
            return;
        }
        workspace.unknown = None;
        let known = workspace.pages.iter().filter(|(_, it)| it.since <= read);
        let known: Vec<PageId> = known.map(|(page, _)| *page).collect();
        known.into_iter().for_each(|page| workspace.settle(page));
        for Differs { page, had, list } in differ {
            // One that has moved since then is somewhere else by now.
            workspace.pages.entry(page).or_insert_with(|| Place {
                list,
                since: read,
                had: Vec::new(),
            });
            workspace.may_be_on(page, had);
        }
    }
}

#[cfg(test)]
#[path = "moves_tests.rs"]
mod tests;
