//! What somebody has just changed, and an index does not have yet.
//!
//! Whoever makes a page and looks for it at once would miss it, and might make it twice. So it is remembered for a
//! short while who has changed which pages, until the index has read them, and their next search waits for that. It
//! waits for nothing that others have changed: how long that takes would tell something about pages that they cannot
//! open. For the same reason nobody waits for a page that they cannot open now, though they may have changed it with
//! another right: a program that is confined to one space waits for nothing of its person elsewhere.
//!
//! A change in the tree comes from where a commit is announced, with whoever has asked for it ([`AskedBy`]). A text
//! comes from where it is saved. The server stores it for search some time later, and only then can the index read it.
//!
//! All of it is in memory. A server that has started knows nothing, and nobody waits for anything.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::pin::pin;
use std::time::Duration;

use tokio::time::Instant;
use uuid::Uuid;
use zettel_api::{PageId, UserId, WorkspaceId};
use zettel_collab::{Batch, Generation, LogSeq, Position};

use super::{Mark, Moves, uuids};
use crate::access::{as_reader, readable_cte};
use crate::body::BodyRef;
use crate::signal::AskedBy;
use crate::{Db, DbError, Scope, WorkspaceSignal};

/// How long a change is remembered. An index that is further behind says so by itself.
const KEPT: Duration = Duration::from_mins(1);
/// How many pages are remembered of one person in one workspace. With more than that nothing is, so whoever keeps an
/// index has to find it behind before it lacks so many: then everybody is told who can read them.
pub const MOST: usize = if cfg!(test) { 5 } else { 20_000 };
/// And of all together.
const MOST_IN_ALL: usize = if cfg!(test) { 8 } else { 100_000 };

/// An entry of the log of a page, in the order in which this server has stored them. Only its own are compared here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Written {
    generation: u32,
    seq: LogSeq,
}

impl Written {
    fn new(generation: Generation, seq: LogSeq) -> Self {
        Self {
            generation: generation.get(),
            seq,
        }
    }
}

/// What an index lacks of a page. If that is nothing, there is no such value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lacks {
    /// It has to read the page after this.
    Reading(Mark),
    /// The text up to this entry has to be stored for search first.
    Text(Written),
    Both(Written, Mark),
}

impl Lacks {
    fn of(text: Option<Written>, reading: Option<Mark>) -> Option<Self> {
        match (text, reading) {
            (Some(text), Some(reading)) => Some(Self::Both(text, reading)),
            (Some(text), None) => Some(Self::Text(text)),
            (None, Some(reading)) => Some(Self::Reading(reading)),
            (None, None) => None,
        }
    }

    fn text(self) -> Option<Written> {
        match self {
            Self::Text(text) | Self::Both(text, _) => Some(text),
            Self::Reading(_) => None,
        }
    }

    fn reading(self) -> Option<Mark> {
        match self {
            Self::Reading(reading) | Self::Both(_, reading) => Some(reading),
            Self::Text(_) => None,
        }
    }

    /// Both of them, the later one of each kind.
    fn and(self, more: Self) -> Self {
        let text = self.text().max(more.text());
        Self::of(text, self.reading().max(more.reading())).unwrap_or(self)
    }

    /// The text of the page was stored for search, up to whatever entry, and announced at this mark.
    fn has_new_text(self, at: Mark) -> Self {
        match self {
            Self::Reading(_) => self,
            Self::Text(_) | Self::Both(..) => self.and(Self::Reading(at)),
        }
    }

    fn is_stored(self, up_to: Written) -> Option<Self> {
        Self::of(self.text().filter(|text| *text > up_to), self.reading())
    }

    fn is_read(self, after: Mark) -> Option<Self> {
        Self::of(self.text(), self.reading().filter(|since| *since > after))
    }
}

#[derive(Debug, Clone, Copy)]
struct Changed {
    lacks: Lacks,
    at: Instant,
}

/// The pages that people have changed and an index lacks.
#[derive(Debug, Default)]
pub(super) struct Own {
    people: HashMap<(WorkspaceId, UserId), HashMap<PageId, Changed>>,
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
        if let AskedBy::Account(user) = asked_by {
            for page in signals.iter().flat_map(WorkspaceSignal::in_search) {
                self.add((workspace, user), *page, Lacks::Reading(at));
            }
            self.keep_within_bounds();
        }
        for signal in signals {
            if let WorkspaceSignal::BodyProjected(page) = signal {
                self.update(workspace, &[*page], |lacks| Some(lacks.has_new_text(at)));
            }
        }
    }

    fn note_text(&mut self, batch: &Batch) {
        let body = batch.body();
        for row in batch.rows() {
            // What the server has written by itself is nobody's.
            if let Some(author) = row.author {
                let text = Lacks::Text(Written::new(body.generation, row.seq));
                self.add((body.workspace, author), body.page, text);
            }
        }
    }

    fn add(&mut self, who: (WorkspaceId, UserId), page: PageId, lacks: Lacks) {
        let at = Instant::now();
        let changed = self.people.entry(who).or_default().entry(page);
        let changed = changed.or_insert(Changed { lacks, at });
        *changed = Changed {
            lacks: changed.lacks.and(lacks),
            at,
        };
    }

    /// To be called after every [`add`](Self::add): nothing else keeps this from growing.
    fn keep_within_bounds(&mut self) {
        if self.swept.is_none_or(|at| at.elapsed() >= KEPT) {
            self.swept = Some(Instant::now());
            for changed in self.people.values_mut() {
                changed.retain(|_, it| it.at.elapsed() < KEPT);
            }
        }
        self.people
            .retain(|_, changed| (1..=MOST).contains(&changed.len()));
        while self.people.values().map(HashMap::len).sum::<usize>() > MOST_IN_ALL {
            let most = self.people.iter().max_by_key(|(_, changed)| changed.len());
            let Some(who) = most.map(|(who, _)| *who) else {
                return;
            };
            self.people.remove(&who);
        }
    }

    /// Something has happened to these pages, whoever has changed them.
    fn update(
        &mut self,
        workspace: WorkspaceId,
        pages: &[PageId],
        what: impl Fn(Lacks) -> Option<Lacks>,
    ) {
        self.people.retain(|(at, _), changed| {
            if *at != workspace {
                return true;
            }
            for page in pages {
                if let Entry::Occupied(mut it) = changed.entry(*page) {
                    match what(it.get().lacks) {
                        Some(lacks) => it.get_mut().lacks = lacks,
                        None => {
                            it.remove();
                        }
                    }
                }
            }
            !changed.is_empty()
        });
    }

    /// The index has these pages as they were read after this.
    pub(super) fn are_read(&mut self, workspace: WorkspaceId, pages: &[PageId], after: Mark) {
        self.update(workspace, pages, |lacks| lacks.is_read(after));
    }

    /// Whatever the index lacks that was there before this is known by other means.
    pub(super) fn is_compared(&mut self, workspace: WorkspaceId, after: Mark) {
        let people = self.people.iter_mut();
        for (_, changed) in people.filter(|((at, _), _)| *at == workspace) {
            changed.retain(|_, it| match it.lacks.is_read(after) {
                Some(lacks) => {
                    it.lacks = lacks;
                    true
                }
                None => false,
            });
        }
    }

    fn of(&self, scope: &Scope) -> HashSet<PageId> {
        let changed = self.people.get(&(scope.workspace_id(), scope.user_id()));
        let changed = changed.into_iter().flatten();
        let new = changed.filter(|(_, it)| it.at.elapsed() < KEPT);
        new.map(|(page, _)| *page).collect()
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
    /// The pages that the caller has changed lately and that they would miss, or find as they were, because no index
    /// has read them since. None that they cannot open now: no search shows them those.
    ///
    /// Without such a change it asks the database nothing.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn own_changes(&self, scope: &Scope) -> Result<HashSet<PageId>, DbError> {
        let changed = self.hub.moves.noted().own.of(scope);
        if changed.is_empty() {
            return Ok(changed);
        }
        let changed: Vec<PageId> = changed.into_iter().collect();
        let open = as_reader::<(Uuid,)>(OPEN_TO_CALLER, scope)
            .bind(uuids(&changed))
            .fetch_all(&self.pool);
        let open = open.await?.into_iter();
        Ok(open.map(|(page,)| PageId(page)).collect())
    }

    /// Waits until an index has these pages as the caller has left them. That may never be: put a limit on it.
    pub async fn own_changes_read(&self, scope: &Scope, pages: &HashSet<PageId>) {
        let moves = &self.hub.moves;
        loop {
            let mut caught_up = pin!(moves.caught_up.notified());
            // From here on nothing is missed.
            caught_up.as_mut().enable();
            if moves.noted().own.of(scope).is_disjoint(pages) {
                return;
            }
            caught_up.await;
        }
    }
}

#[cfg(test)]
#[path = "own_tests.rs"]
mod tests;
