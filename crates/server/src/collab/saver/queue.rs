//! Which pages are saved next, and which of them together.
//!
//! One transaction for many pages is what makes it possible to save 50 times a second. Its price is that
//! one page can spoil it for the others in it. So a page that was in a save which failed goes by itself
//! next, and one that fails by itself while others are saved has a connection of its own from then on.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::mpsc;
use zettel_collab::{Batch, BatchOutcome, SaveResult, SaveSlot};

use super::out::{Out, Sent};

/// How many transactions there are at a time: for pages without trouble, and in all.
const AT_ONCE: usize = 4;
/// How many of these may be for one page each.
const ALONE_AT_ONCE: usize = 2;
/// Beside those, for pages that have failed by themselves.
const RETRIES_AT_ONCE: usize = 1;

/// A page with more than this waiting gets a transaction of its own: writing it takes longer.
const LARGE: usize = 256 << 10;
/// What one transaction holds of all its pages together, with what it takes in memory.
const TOGETHER: usize = 1 << 20;

const FIRST_RETRY: Duration = Duration::from_millis(250);
const LAST_RETRY: Duration = Duration::from_secs(5);
/// After a page was locked by somebody else, which costs the others in the save nothing.
const FIRST_LOOK: Duration = Duration::from_millis(20);
const LAST_LOOK: Duration = Duration::from_millis(250);

/// Which room it is. The server never gives out the same twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(in crate::collab) struct RoomId(pub(in crate::collab) u64);

/// What the saver needs of a room.
#[derive(Debug, Clone)]
pub(in crate::collab) struct Page {
    pub(in crate::collab) slot: Arc<SaveSlot>,
    pub(in crate::collab) outcomes: mpsc::Sender<BatchOutcome>,
}

/// What a page has been through since it was last saved. The number says how often in a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Trouble {
    None,
    Locked(u32),
    /// A save that it was in failed. Nobody knows whether that was because of this page, or because the
    /// database is away.
    Suspected(u32),
    /// It failed by itself, while others were saved.
    Proven(u32),
}

/// Whose connections a save takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Lane {
    Together,
    Alone,
    Retry,
}

#[derive(Debug)]
struct Entry {
    page: Page,
    /// Since which place in the line it has something to save.
    waits: Option<u64>,
    not_before: Option<Instant>,
    trouble: Trouble,
}

impl Entry {
    fn lane(&self) -> Lane {
        match self.trouble {
            Trouble::Proven(_) => Lane::Retry,
            Trouble::Suspected(_) => Lane::Alone,
            Trouble::None | Trouble::Locked(_) if self.weight() > LARGE => Lane::Alone,
            Trouble::None | Trouble::Locked(_) => Lane::Together,
        }
    }

    /// Those with the least trouble go first.
    fn failures(&self) -> u32 {
        match self.trouble {
            Trouble::None | Trouble::Locked(_) => 0,
            Trouble::Suspected(times) | Trouble::Proven(times) => times,
        }
    }

    fn weight(&self) -> usize {
        self.page.slot.unsaved().bytes
    }

    fn is_due(&self, now: Instant) -> bool {
        self.not_before.is_none_or(|at| at <= now)
    }
}

/// One transaction.
#[derive(Debug)]
pub(super) struct Save {
    pub(super) lane: Lane,
    pub(super) pages: Vec<(RoomId, Arc<Batch>)>,
    pub(super) started: Instant,
    /// The same pages, for as long as this save goes on.
    _sent: Sent,
}

/// How it ended for the pages in it: each by itself, or all of them.
#[derive(Debug)]
pub(super) enum Ended {
    Each(Vec<BatchOutcome>),
    /// [`SaveResult::Failed`] or [`SaveResult::Unclear`].
    All(SaveResult),
}

#[derive(Debug)]
pub(super) enum Next {
    Start(Save),
    /// Nothing can start before, unless something else happens.
    At(Instant),
    Nothing,
}

#[derive(Debug, Default)]
struct Running {
    together: usize,
    alone: usize,
    retries: usize,
}

impl Running {
    fn count(&mut self, lane: Lane) -> &mut usize {
        match lane {
            Lane::Together => &mut self.together,
            Lane::Alone => &mut self.alone,
            Lane::Retry => &mut self.retries,
        }
    }

    fn has_room(&self, lane: Lane) -> bool {
        let is_one_free = self.together + self.alone < AT_ONCE;
        match lane {
            Lane::Together => is_one_free,
            Lane::Alone => is_one_free && self.alone < ALONE_AT_ONCE,
            Lane::Retry => self.retries < RETRIES_AT_ONCE,
        }
    }
}

/// Every open room, and which of them have something to save.
#[derive(Debug, Default)]
pub(super) struct Queue {
    entries: BTreeMap<RoomId, Entry>,
    places: u64,
    running: Running,
    out: Out,
    /// When a save last ended that stored something.
    succeeded: Option<Instant>,
}

impl Queue {
    pub(super) fn add(&mut self, id: RoomId, page: Page) {
        let entry = Entry {
            page,
            waits: None,
            not_before: None,
            trouble: Trouble::None,
        };
        self.entries.insert(id, entry);
    }

    pub(super) fn out(&self) -> &Out {
        &self.out
    }

    pub(super) fn forget(&mut self, id: RoomId) {
        self.entries.remove(&id);
    }

    /// The page has a batch to take.
    pub(super) fn ready(&mut self, id: RoomId) {
        if let Some(entry) = self.entries.get_mut(&id)
            && entry.waits.is_none()
        {
            entry.waits = Some(self.places);
            self.places += 1;
        }
    }

    /// The next save, or when to ask again. While one of many pages is on its way, the next one of those starts at
    /// `together_from` at the earliest. With none on its way, there is nothing to wait for.
    pub(super) fn next(&mut self, now: Instant, together_from: Option<Instant>) -> Next {
        let together_from = together_from.filter(|_| self.running.together > 0);
        let is_time = together_from.is_none_or(|at| at <= now);
        for lane in [Lane::Together, Lane::Alone, Lane::Retry] {
            let may_start = self.running.has_room(lane) && (is_time || lane != Lane::Together);
            if !may_start {
                continue;
            }
            // A slot can be empty by now, because the room is over.
            while let Some(chosen) = self.choose(lane, now) {
                let pages = self.take(chosen, now);
                if !pages.is_empty() {
                    *self.running.count(lane) += 1;
                    // While the lock on this queue is held, so nobody finds a batch gone and its page back.
                    let sent = pages.iter().map(|(_, batch)| batch.body().page);
                    return Next::Start(Save {
                        lane,
                        _sent: self.out.send(sent),
                        pages,
                        started: now,
                    });
                }
            }
        }
        let soonest = self.waiting().filter_map(|(_, entry)| {
            let lane = entry.lane();
            let from = together_from.filter(|_| lane == Lane::Together);
            let at = from.max(entry.not_before).unwrap_or(now);
            self.running.has_room(lane).then_some(at)
        });
        soonest.min().map_or(Next::Nothing, Next::At)
    }

    fn waiting(&self) -> impl Iterator<Item = (RoomId, &Entry)> {
        let entries = self.entries.iter().map(|(id, entry)| (*id, entry));
        entries.filter(|(_, entry)| entry.waits.is_some())
    }

    /// Those that go into the next transaction of this lane. `None` if there are none.
    fn choose(&self, lane: Lane, now: Instant) -> Option<Vec<RoomId>> {
        let due = self
            .waiting()
            .filter(|(_, entry)| entry.is_due(now) && entry.lane() == lane);
        let mut due: Vec<_> = due
            .map(|(id, entry)| (entry.failures(), entry.waits, id, entry.weight()))
            .collect();
        due.sort_unstable();
        if lane != Lane::Together {
            due.truncate(1);
        }
        let mut bytes = 0;
        let fits = due.into_iter().take_while(|(_, _, _, weight)| {
            let is_first = bytes == 0;
            bytes += weight;
            is_first || bytes <= TOGETHER
        });
        let chosen: Vec<_> = fits.map(|(_, _, id, _)| id).collect();
        (!chosen.is_empty()).then_some(chosen)
    }

    fn take(&mut self, chosen: Vec<RoomId>, now: Instant) -> Vec<(RoomId, Arc<Batch>)> {
        let batches = chosen.into_iter().filter_map(|id| {
            let entry = self.entries.get_mut(&id)?;
            entry.waits = None;
            Some((id, entry.page.slot.freeze(now)?))
        });
        batches.collect()
    }

    /// Remembers how a save went, and gives what each room has to be told. A room that has gone needs to
    /// hear nothing.
    pub(super) fn ended(
        &mut self,
        save: &Save,
        ended: Ended,
        now: Instant,
    ) -> Vec<(mpsc::Sender<BatchOutcome>, BatchOutcome)> {
        let running = self.running.count(save.lane);
        *running = running.saturating_sub(1);
        let outcomes = match ended {
            Ended::Each(outcomes) => outcomes,
            Ended::All(result) => {
                let batches = save.pages.iter();
                batches.map(|(_, batch)| batch.ended(result)).collect()
            }
        };
        let was_alone = save.pages.len() == 1;
        let is_away = self.succeeded.is_none_or(|at| at < save.started);
        let mut told = Vec::new();
        for ((id, _), outcome) in save.pages.iter().zip(outcomes) {
            let result = outcome.result();
            if result == SaveResult::Saved {
                self.succeeded = Some(now);
            }
            if let Some(entry) = self.entries.get_mut(id) {
                entry.trouble = entry.trouble.after(result, was_alone, is_away);
                entry.not_before = Some(now + entry.trouble.pause());
                told.push((entry.page.outcomes.clone(), outcome));
            }
        }
        told
    }
}

impl Trouble {
    /// `is_away`: nothing else was saved either since this save began, so it may not be the page's fault.
    fn after(self, result: SaveResult, was_alone: bool, is_away: bool) -> Self {
        match result {
            SaveResult::Saved
            | SaveResult::Conflict
            | SaveResult::Gone
            | SaveResult::Replaced
            | SaveResult::Damaged => Self::None,
            SaveResult::Locked => match self {
                Self::Locked(times) => Self::Locked(times.saturating_add(1)),
                Self::None | Self::Suspected(_) | Self::Proven(_) => Self::Locked(1),
            },
            SaveResult::Failed | SaveResult::Unclear => match self {
                Self::Proven(times) => Self::Proven(times.saturating_add(1)),
                Self::None | Self::Locked(_) | Self::Suspected(_) if !was_alone => {
                    Self::Suspected(0)
                }
                Self::None | Self::Locked(_) if is_away => Self::Suspected(1),
                Self::Suspected(times) if is_away => Self::Suspected(times.saturating_add(1)),
                Self::None | Self::Locked(_) | Self::Suspected(_) => Self::Proven(1),
            },
        }
    }

    fn pause(self) -> Duration {
        let doubled = |first: Duration, times: u32, last: Duration| {
            let factor = 1 << times.saturating_sub(1).min(10);
            (first * factor).min(last)
        };
        match self {
            Self::None | Self::Suspected(0) => Duration::ZERO,
            Self::Locked(times) => doubled(FIRST_LOOK, times, LAST_LOOK),
            Self::Suspected(times) | Self::Proven(times) => doubled(FIRST_RETRY, times, LAST_RETRY),
        }
    }
}

#[cfg(test)]
#[path = "queue_tests.rs"]
mod tests;
