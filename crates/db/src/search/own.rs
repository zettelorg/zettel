//! What somebody has just changed, and an index does not have yet.
//!
//! Whoever makes a page and looks for it at once would miss it, and might make it twice. So it is remembered for a
//! short while who has changed which pages, until the index has read them, and their next search waits for that. It
//! waits for nothing that others have changed: how long that takes would tell something about pages that they cannot
//! open. For the same reason nobody waits for a page that they cannot open now, though they could when they changed it.
//!
//! A person at a browser and each of their programs are others to each other here ([`Author`]). Somebody who types
//! always has text that is not read yet, and a program of theirs that looks for something else would never get an
//! answer that is complete.
//!
//! A change in the tree comes from where a commit is announced, with whoever has asked for it ([`AskedBy`]). A text
//! comes from where it is saved. The server stores it for search some time later, and only then can the index read it. So
//! it is with another name for a tag, which may be on very many pages: that they are read again is stored, and done later.
//!
//! How long somebody waits is counted from the change, and not from the search. So a change that no index gets to read
//! costs its author one wait, however often they search.
//!
//! All of it is in memory. A server that has started knows nothing, and nobody waits for anything.

mod change;

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::pin::pin;
use std::time::Duration;

use tokio::time::Instant;
use uuid::Uuid;
use zettel_api::{PageId, WorkspaceId};
use zettel_collab::{Batch, Position};

use self::change::{Besides, Change, Changed, KEPT, Lacks, Written};
use super::{Mark, Moves, uuids};
use crate::access::{as_reader, readable_cte};
use crate::body::BodyRef;
use crate::signal::{AskedBy, Author};
use crate::{Db, DbError, Scope, WorkspaceSignal};

/// How many pages of one author in one workspace are remembered by name. Of more it is only known that there are some:
/// see [`Besides`].
const MOST: usize = if cfg!(test) { 5 } else { 20_000 };
/// And of all together.
const MOST_IN_ALL: usize = if cfg!(test) { 8 } else { 100_000 };

/// What is known of one author in one workspace.
#[derive(Debug, Default)]
struct Known {
    pages: HashMap<PageId, Changed>,
    besides: Besides,
}

impl Known {
    fn is_empty(&self) -> bool {
        self.pages.is_empty() && matches!(self.besides, Besides::Nothing)
    }

    /// What `left` leaves of each page.
    fn keep(&mut self, left: impl Fn(Change) -> Option<Change>) {
        self.pages.retain(|_, changed| match changed.left(&left) {
            Some(rest) => {
                *changed = rest;
                true
            }
            None => false,
        });
    }

    fn forget_old(&mut self) {
        self.keep(Change::if_new);
        self.besides = self.besides.if_new();
    }

    /// Forgets which pages they were, and never that there were some: a search would call an answer complete that lacks
    /// them.
    fn forget_which(&mut self) {
        for Changed { first, later } in std::mem::take(&mut self.pages).into_values() {
            self.besides = later
                .into_iter()
                .fold(self.besides.and(first), Besides::and);
        }
    }

    fn is_unread(&self, page: PageId) -> bool {
        let changed = self.pages.get(&page);
        changed.is_some_and(|it| it.if_new().is_some())
    }
}

/// What somebody has changed lately and no index has read since: see [`Db::own_changes`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OwnUnread {
    /// Each page with the moment of the first change of it that is not read.
    pages: HashMap<PageId, Instant>,
    /// The same of those that are not known by name, if there are any.
    besides: Option<Instant>,
}

impl OwnUnread {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pages.is_empty() && self.besides.is_none()
    }

    /// The pages that are known by name and that somebody still waits for who waits so long after a change.
    #[must_use]
    pub fn awaited(&self, patience: Duration) -> HashSet<PageId> {
        let pages = self.pages.iter();
        let awaited = pages.filter(|(_, since)| since.elapsed() < patience);
        awaited.map(|(page, _)| *page).collect()
    }
}

/// Some of what somebody has changed was not read in time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StillUnread;

/// The pages that people have changed and an index lacks.
#[derive(Debug, Default)]
pub(super) struct Own {
    authors: HashMap<(WorkspaceId, Author), Known>,
    /// When the old ones were removed the last time.
    swept: Option<Instant>,
}

impl Own {
    pub(super) fn note(
        &mut self,
        workspace: WorkspaceId,
        signals: &[WorkspaceSignal],
        asked_by: AskedBy,
        at: Mark,
    ) {
        if let AskedBy::Somebody(author) = asked_by {
            let who = (workspace, author);
            for signal in signals {
                for page in signal.in_search() {
                    self.add(who, *page, Change::now(Lacks::reading(at)));
                }
                if let WorkspaceSignal::SearchedLater(pages) = signal {
                    for page in pages {
                        self.add(who, *page, Change::now(Lacks::told_later()));
                    }
                }
            }
            self.keep_within_bounds();
        }
        for signal in signals {
            if let WorkspaceSignal::BodyProjected(page) = signal {
                self.update(workspace, &[*page], |lacks| Some(lacks.has_new_text(at)));
            }
            if let WorkspaceSignal::SearchedAnew(pages) = signal {
                self.update(workspace, pages, |lacks| Some(lacks.is_told(at)));
            }
        }
    }

    fn note_text(&mut self, batch: &Batch) {
        let body = batch.body();
        for row in batch.rows() {
            // What the server has written by itself is nobody's.
            if let Some(account) = row.author {
                let author = Author::of_edit(account, row.through);
                let text = Lacks::text(Written::new(body.generation, row.seq));
                self.add((body.workspace, author), body.page, Change::now(text));
            }
        }
    }

    fn add(&mut self, who: (WorkspaceId, Author), page: PageId, change: Change) {
        let changed = self.authors.entry(who).or_default().pages.entry(page);
        changed
            .and_modify(|it| it.add(change))
            .or_insert_with(|| change.into());
    }

    /// To be called after every [`add`](Self::add): nothing else keeps this from growing.
    fn keep_within_bounds(&mut self) {
        if self.swept.is_none_or(|at| at.elapsed() >= KEPT) {
            self.swept = Some(Instant::now());
            self.authors.values_mut().for_each(Known::forget_old);
        }
        let too_many = self.authors.values_mut();
        too_many
            .filter(|known| known.pages.len() > MOST)
            .for_each(Known::forget_which);
        while self.named() > MOST_IN_ALL {
            let most = self.authors.values_mut().max_by_key(|it| it.pages.len());
            let Some(most) = most else {
                break;
            };
            most.forget_which();
        }
        self.authors.retain(|_, known| !known.is_empty());
    }

    /// How many pages are remembered by name.
    fn named(&self) -> usize {
        self.authors.values().map(|known| known.pages.len()).sum()
    }

    /// Something has happened in this workspace, whoever has changed what there.
    fn in_workspace(&mut self, workspace: WorkspaceId, what: impl Fn(&mut Known)) {
        self.authors.retain(|(at, _), known| {
            if *at == workspace {
                what(known);
            }
            !known.is_empty()
        });
    }

    /// The same to these pages.
    fn update(
        &mut self,
        workspace: WorkspaceId,
        pages: &[PageId],
        what: impl Fn(Lacks) -> Option<Lacks>,
    ) {
        let left = |change: Change| what(change.lacks).map(|lacks| Change { lacks, ..change });
        self.in_workspace(workspace, |known| {
            for page in pages {
                if let Entry::Occupied(mut changed) = known.pages.entry(*page) {
                    match changed.get().left(left) {
                        Some(rest) => *changed.get_mut() = rest,
                        None => {
                            changed.remove();
                        }
                    }
                }
            }
        });
    }

    /// The index has these pages as they were read after this.
    pub(super) fn are_read(&mut self, workspace: WorkspaceId, pages: &[PageId], after: Mark) {
        self.update(workspace, pages, |lacks| lacks.is_read(after));
    }

    /// Whatever the index lacks that was there before this is known by other means.
    pub(super) fn is_compared(&mut self, workspace: WorkspaceId, after: Mark) {
        self.in_workspace(workspace, |known| {
            known.keep(|change| {
                let lacks = change.lacks.is_read(after)?;
                Some(Change { lacks, ..change })
            });
            known.besides = known.besides.is_compared(after);
        });
    }

    fn of(&self, scope: &Scope) -> OwnUnread {
        let known = self.authors.get(&(scope.workspace_id(), scope.author()));
        let Some(Known { pages, besides }) = known else {
            return OwnUnread::default();
        };
        let new = pages
            .iter()
            .filter_map(|(page, it)| Some((*page, it.if_new()?.first.times.first)));
        OwnUnread {
            pages: new.collect(),
            besides: besides.if_new().times().map(|times| times.first),
        }
    }

    /// When the last of these changes was made that is still not read. `None` if all are.
    fn last_unread(&self, scope: &Scope, of: &OwnUnread) -> Option<Instant> {
        let known = (scope.workspace_id(), scope.author());
        let known = self.authors.get(&known)?;
        let has_besides = known.besides.if_new().times().is_some();
        // Then these may be among those that nobody can name any more.
        let is_lost = has_besides && of.besides.is_none();
        let pages = of.pages.iter();
        let pages = pages.filter(|(page, _)| is_lost || known.is_unread(**page));
        let besides = of.besides.filter(|_| has_besides);
        pages.map(|(_, since)| *since).chain(besides).max()
    }
}

impl Moves {
    /// Notes what people have typed, or had a program write. These batches are stored, and nobody has heard of that.
    pub(crate) fn note_text<'a>(&self, stored: impl Iterator<Item = &'a Batch>) {
        let mut noted = self.noted();
        stored.for_each(|batch| noted.own.note_text(batch));
        noted.own.keep_within_bounds();
    }

    /// The text of a page is stored for search up to this entry. Call it after that was announced: in between, whoever
    /// has written it would seem to wait for nothing.
    pub(crate) fn text_is_stored(&self, body: &BodyRef, up_to: Position) {
        let up_to = Written::new(up_to.generation, up_to.seq);
        let mut noted = self.noted();
        let (workspace, page) = (body.workspace_id(), body.page_id());
        noted
            .own
            .update(workspace, &[page], |lacks| lacks.is_stored(up_to));
        self.caught_up.notify_waiters();
    }
}

/// Those of `$5` that the caller can open. The question whether a page is readable is asked as in `check.rs`.
const OPEN_TO_CALLER: &str = concat!(
    readable_cte!(),
    " SELECT p.id FROM pages p
       WHERE p.workspace_id = $1 AND p.id = ANY($5) AND p.trashed_at IS NULL
         AND (p.access_list_id IN (SELECT id FROM readable)) IS TRUE"
);

impl Db {
    /// What the caller has changed lately and would miss, or find as it was, because no index has read it since. No page
    /// that they cannot open now: no search shows them those. If there are too many to name, it only says that there are
    /// some. That is about their own changes, too.
    ///
    /// Without such a change it asks the database nothing.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn own_changes(&self, scope: &Scope) -> Result<OwnUnread, DbError> {
        let mut unread = self.hub.moves.noted().own.of(scope);
        if unread.pages.is_empty() {
            return Ok(unread);
        }
        let changed: Vec<PageId> = unread.pages.keys().copied().collect();
        let open = as_reader::<(Uuid,)>(OPEN_TO_CALLER, scope)
            .bind(uuids(&changed))
            .fetch_all(&self.pool);
        let open = open.await?.into_iter();
        let open: HashSet<PageId> = open.map(|(page,)| PageId(page)).collect();
        unread.pages.retain(|page, _| open.contains(page));
        Ok(unread)
    }

    /// Waits until an index has all of this as the caller has left it, and for each change no longer than `patience`
    /// after it was made.
    ///
    /// # Errors
    ///
    /// [`StillUnread`] as soon as there is nothing left to wait for, and not all of it is read.
    pub async fn own_changes_read(
        &self,
        scope: &Scope,
        unread: &OwnUnread,
        patience: Duration,
    ) -> Result<(), StillUnread> {
        let moves = &self.hub.moves;
        loop {
            let mut caught_up = pin!(moves.caught_up.notified());
            // From here on nothing is missed.
            caught_up.as_mut().enable();
            let last = moves.noted().own.last_unread(scope, unread);
            let Some(last) = last else {
                return Ok(());
            };
            if last.elapsed() >= patience {
                return Err(StillUnread);
            }
            // Either way it looks again.
            let _ = tokio::time::timeout_at(last + patience, caught_up).await;
        }
    }
}

#[cfg(test)]
#[path = "own_tests.rs"]
mod tests;
