//! The threads about words that this server is making (`place.rs`), from before their rows are written until
//! it is known what became of their marks.
//!
//! A thread that is not there is a row, and the database cannot tell one that is on its way from one that was
//! given up. This server can, for its own: here is every one that it has begun and not seen the end of. So a
//! row that is not there and not here is nobody's, as long as this server is the one that writes: it takes no
//! room on its page, and it is taken away (`Db::tidy_placings`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use zettel_api::{PageId, ThreadId, WorkspaceId};

use crate::WorkspaceSignal;

/// What is announced once the thread is there.
#[derive(Debug)]
struct Waiting {
    workspace: WorkspaceId,
    signals: Vec<WorkspaceSignal>,
}

#[derive(Debug)]
enum State {
    /// Its rows are being written, or will not be.
    Begun,
    /// Its rows are written, and its mark is on its way.
    Written(Waiting),
    /// Its mark is stored. It stays here while others are made on its page, who count it: see
    /// [`Placings::live_on`].
    There,
    /// Whoever made it has stopped waiting, and nobody but the saver hears how it ends. It stays for as long
    /// as this server runs: a mark that is stored late finds its row.
    Lost(Waiting),
}

impl State {
    /// Whether it may still become one that is there.
    const fn is_under_way(&self) -> bool {
        match self {
            Self::Begun | Self::Written(_) | Self::Lost(_) => true,
            Self::There => false,
        }
    }

    /// Whether somebody here still waits for it.
    const fn is_awaited(&self) -> bool {
        match self {
            Self::Begun | Self::Written(_) => true,
            Self::There | Self::Lost(_) => false,
        }
    }
}

#[derive(Debug)]
struct Placing {
    page: PageId,
    state: State,
}

/// See the module. A handle of the one list that a server has.
#[derive(Debug, Clone, Default)]
pub(crate) struct Placings(Arc<Mutex<HashMap<ThreadId, Placing>>>);

/// That the mark of a thread is stored, and the thread is there with it. Only the transaction that stores marks
/// makes one (`confirm_marks`), after it has read the row as one that is there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Confirmed {
    workspace: WorkspaceId,
    thread: ThreadId,
}

impl Confirmed {
    pub(super) const fn read(workspace: WorkspaceId, thread: ThreadId) -> Self {
        Self { workspace, thread }
    }

    pub(super) const fn at(self) -> (WorkspaceId, ThreadId) {
        (self.workspace, self.thread)
    }
}

/// One thread that is being made. Whoever has it says if it is given up. One that is only dropped after its
/// rows were written is [`State::Lost`], which is always safe: its row stays.
#[derive(Debug)]
pub(super) struct UnderWay {
    placings: Placings,
    page: PageId,
    thread: ThreadId,
    is_given_up: bool,
}

impl Placings {
    fn lock(&self) -> MutexGuard<'_, HashMap<ThreadId, Placing>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Begins a thread on `page`, before anything of it is written, and makes its id.
    pub(super) fn start(&self, page: PageId) -> UnderWay {
        let thread = ThreadId::generate();
        let state = State::Begun;
        self.lock().insert(thread, Placing { page, state });
        UnderWay {
            placings: self.clone(),
            page,
            thread,
            is_given_up: false,
        }
    }

    /// How many threads of the page are on their way to be there, without `but`.
    pub(super) fn on_their_way(&self, page: PageId, but: Option<ThreadId>) -> usize {
        let all = self.lock();
        let of_page = all.iter().filter(|(thread, placing)| {
            placing.page == page && placing.state.is_under_way() && Some(**thread) != but
        });
        of_page.count()
    }

    /// The threads of the page that this server is making, and those that it has made since the oldest of
    /// them began. Whoever marks words reads the rows of the page after their own thread has begun, and asks
    /// here when the room comes to the mark: together that is every thread whose mark the words can carry.
    pub(super) fn live_on(&self, page: PageId) -> Vec<ThreadId> {
        let all = self.lock();
        let of_page = all.iter().filter(|(_, placing)| placing.page == page);
        of_page.map(|(thread, _)| *thread).collect()
    }

    /// Every thread whose row may be written and not there, and is not to be taken away.
    pub(super) fn kept(&self) -> Vec<ThreadId> {
        let all = self.lock();
        let kept = all.iter().filter(|(_, it)| it.state.is_under_way());
        kept.map(|(thread, _)| *thread).collect()
    }

    /// Those of which nobody here hears how they end.
    pub(super) fn lost(&self) -> Vec<ThreadId> {
        let all = self.lock();
        let lost = all
            .iter()
            .filter(|(_, it)| matches!(it.state, State::Lost(_)));
        lost.map(|(thread, _)| *thread).collect()
    }

    /// The mark of this thread is stored: what it waited to announce, for whoever heard so to announce. The
    /// second time there is nothing, and for a thread that is not from here never.
    pub(super) fn stored(
        &self,
        confirmed: Confirmed,
    ) -> Option<(WorkspaceId, Vec<WorkspaceSignal>)> {
        let mut all = self.lock();
        let placing = all.get_mut(&confirmed.thread)?;
        let page = placing.page;
        let waiting = match std::mem::replace(&mut placing.state, State::There) {
            State::Written(waiting) => waiting,
            State::Lost(waiting) => {
                all.remove(&confirmed.thread);
                settle(&mut all, page);
                waiting
            }
            // Its rows are not committed, as far as anybody here knows, or it was told before.
            state @ (State::Begun | State::There) => {
                placing.state = state;
                return None;
            }
        };
        Some((waiting.workspace, waiting.signals))
    }

    fn end(&self, thread: ThreadId, is_given_up: bool) {
        let mut all = self.lock();
        let Some(placing) = all.get_mut(&thread) else {
            return;
        };
        let page = placing.page;
        match std::mem::replace(&mut placing.state, State::There) {
            State::Written(waiting) if !is_given_up => placing.state = State::Lost(waiting),
            // Nothing of it is on its way.
            State::Begun | State::Written(_) => {
                all.remove(&thread);
            }
            State::There => {}
            State::Lost(waiting) => placing.state = State::Lost(waiting),
        }
        settle(&mut all, page);
    }
}

/// Forgets the threads of a page that are there, once nobody makes another one beside them.
fn settle(all: &mut HashMap<ThreadId, Placing>, page: PageId) {
    let of_page = |placing: &Placing| placing.page == page;
    if !all.values().any(|it| of_page(it) && it.state.is_awaited()) {
        all.retain(|_, it| !of_page(it) || it.state.is_under_way());
    }
}

impl UnderWay {
    pub(super) const fn thread(&self) -> ThreadId {
        self.thread
    }

    pub(super) const fn page(&self) -> PageId {
        self.page
    }

    /// Its rows are written, with this to announce once it is there.
    pub(super) fn written(&self, workspace: WorkspaceId, signals: Vec<WorkspaceSignal>) {
        let mut all = self.placings.lock();
        if let Some(placing) = all.get_mut(&self.thread) {
            placing.state = State::Written(Waiting { workspace, signals });
        }
    }

    /// Whether its mark is stored, as whoever stored it has said.
    pub(super) fn is_there(&self) -> bool {
        let all = self.placings.lock();
        let state = all.get(&self.thread).map(|placing| &placing.state);
        matches!(state, Some(State::There))
    }

    /// Its mark never will be stored: the room was not asked, or has said no.
    pub(super) fn give_up(mut self) {
        self.is_given_up = true;
    }
}

impl Drop for UnderWay {
    fn drop(&mut self) {
        self.placings.end(self.thread, self.is_given_up);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(placings: &Placings, page: PageId) -> UnderWay {
        let made = placings.start(page);
        made.written(WorkspaceId::generate(), Vec::new());
        made
    }

    fn confirmed(thread: ThreadId) -> Confirmed {
        Confirmed::read(WorkspaceId::generate(), thread)
    }

    /// A thread counts on its page from before its rows are written until its end is known. One whose rows
    /// were never written is forgotten, one that is given up as well, and one whose end nobody hears stays.
    #[test]
    fn a_thread_is_under_way_until_somebody_says_how_it_ended() {
        let placings = Placings::default();
        let (here, elsewhere) = (PageId::generate(), PageId::generate());
        let first = placings.start(here);
        let second = written(&placings, here);
        let third = written(&placings, here);
        assert_eq!(placings.on_their_way(here, None), 3);
        assert_eq!(placings.on_their_way(here, Some(first.thread())), 2);
        assert_eq!(placings.on_their_way(elsewhere, None), 0);
        drop(first);
        second.give_up();
        assert_eq!(placings.kept(), [third.thread()]);
        assert!(placings.lost().is_empty());
        let lost = third.thread();
        drop(third);
        assert_eq!(placings.kept(), [lost]);
        assert_eq!(placings.lost(), [lost]);
        assert_eq!(placings.on_their_way(here, None), 1);
        // It was stored after all, which is told once.
        assert!(placings.stored(confirmed(lost)).is_some());
        assert!(placings.stored(confirmed(lost)).is_none());
        assert!(placings.lock().is_empty());
    }

    /// Whoever marks words while others do counts every thread that was made since they began, and nobody
    /// is told of a thread that is not from here.
    #[test]
    fn a_thread_that_is_made_beside_another_stays_known_to_it() {
        let placings = Placings::default();
        let here = PageId::generate();
        let slow = written(&placings, here);
        let fast = written(&placings, here);
        let made = fast.thread();
        assert!(!fast.is_there());
        assert!(placings.stored(confirmed(made)).is_some());
        assert!(fast.is_there());
        drop(fast);
        let mut live = placings.live_on(here);
        live.sort();
        let mut both = [slow.thread(), made];
        both.sort();
        assert_eq!(live, both);
        // Only one of them is still on its way.
        assert_eq!(placings.kept(), [slow.thread()]);
        assert_eq!(placings.on_their_way(here, None), 1);
        slow.give_up();
        assert!(placings.live_on(here).is_empty());
        assert!(placings.lock().is_empty());
        assert!(placings.stored(confirmed(ThreadId::generate())).is_none());
    }
}
