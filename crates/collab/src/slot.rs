//! What has been taken and is not saved yet, and in which pieces it is saved.
//!
//! The room fills a [`SaveSlot`], the server's saver empties it, each at its own pace. The slot is
//! the only place that turns taken updates into stored ones, and it does so only for the very batch
//! that was handed out.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

use zettel_api::UserId;
use zettel_doc::engine::Remains;

use crate::batch::{
    Batch, BatchOutcome, BodyId, EditTicket, Group, Row, SaveResult, Settled, StoredBatch, Unsaved,
};
use crate::close::CloseReason;
use crate::note::{Note, NoteBook, NoteStep};
use crate::policy::Policy;
use crate::position::LogSeq;

#[derive(Debug)]
enum Out {
    /// The saver has it since then.
    Handed(Arc<Batch>, Instant),
    /// It came back and was not stored.
    Returned(Arc<Batch>),
}

impl Out {
    fn batch(&self) -> &Arc<Batch> {
        match self {
            Self::Handed(batch, _) | Self::Returned(batch) => batch,
        }
    }
}

#[derive(Debug, Default)]
struct Content {
    pending: VecDeque<Group>,
    /// Of everything in here, whether it is out or not.
    unsaved: Unsaved,
    shares: BTreeMap<UserId, Unsaved>,
    out: Option<Out>,
    /// The notes as they are when all that is out is stored, and nothing that is pending.
    notes: NoteBook,
    /// The room checks what is in here, so nothing new is handed out.
    held: bool,
}

/// Taken but not stored updates of one room.
///
/// It has a lock because the room and the saver both use it. Nothing waits while holding it.
#[derive(Debug)]
pub struct SaveSlot {
    body: BodyId,
    batch_bytes: usize,
    batch_rows: usize,
    content: Mutex<Content>,
}

impl SaveSlot {
    /// It knows no notes yet: see [`SaveSlot::reload_notes`].
    pub(crate) fn new(body: BodyId, policy: &Policy) -> Self {
        Self {
            body,
            batch_bytes: policy.batch_bytes,
            batch_rows: policy.batch_rows,
            content: Mutex::default(),
        }
    }

    /// Nothing panics while it holds the lock, and if something did, the updates are still the only
    /// copy there is.
    fn content(&self) -> MutexGuard<'_, Content> {
        self.content.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The next batch to save, or `None` while one is out or nothing waits. A batch that came back
    /// unsaved is the next one, unchanged. `now` is remembered, in case that it never ends.
    #[must_use]
    pub fn freeze(&self, now: Instant) -> Option<Arc<Batch>> {
        let mut content = self.content();
        let batch = match content.out.take() {
            Some(Out::Handed(batch, since)) => {
                content.out = Some(Out::Handed(batch, since));
                return None;
            }
            Some(Out::Returned(batch)) => batch,
            None => Arc::new(self.cut(&mut content)?),
        };
        content.out = Some(Out::Handed(Arc::clone(&batch), now));
        Some(batch)
    }

    /// Takes a batch back that was handed out before `then` and has not ended. Nobody knows whether it
    /// was stored, so it goes again as it is, under the same numbers. Should the first try end up in
    /// the database after all, the next one finds exactly its rows there.
    pub(crate) fn take_back(&self, then: Instant) -> bool {
        let mut content = self.content();
        match content.out.take() {
            Some(Out::Handed(batch, since)) if since <= then => {
                content.out = Some(Out::Returned(batch));
                true
            }
            other => {
                content.out = other;
                false
            }
        }
    }

    fn cut(&self, content: &mut Content) -> Option<Batch> {
        if content.held {
            return None;
        }
        let first = content.pending.front()?.first;
        let (mut bytes, mut rows, mut groups) = (0, 0, Vec::new());
        while let Some(group) = content.pending.front() {
            bytes += group.bytes();
            rows += group.rows.len();
            let is_full = bytes > self.batch_bytes || rows > self.batch_rows;
            if is_full && !groups.is_empty() {
                break;
            }
            groups.extend(content.pending.pop_front());
        }
        if content.pending.is_empty() {
            // It would keep the room for all that were in it.
            content.pending = VecDeque::new();
        }
        let after = content
            .notes
            .follow(groups.iter().flat_map(|group| &group.notes));
        Some(Batch {
            body: self.body,
            first,
            groups,
            after,
            notes: OnceLock::new(),
        })
    }

    /// Everything that was taken and is not known to be stored.
    #[must_use]
    pub fn unsaved(&self) -> Unsaved {
        self.content().unsaved
    }

    /// What of it is from this account.
    #[must_use]
    pub fn unsaved_of(&self, account: UserId) -> Unsaved {
        let share = self.content().shares.get(&account).copied();
        share.unwrap_or_default()
    }

    /// Everybody who has something unsaved.
    pub(crate) fn shares(&self) -> BTreeMap<UserId, Unsaved> {
        self.content().shares.clone()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        let content = self.content();
        content.out.is_none() && content.pending.is_empty()
    }

    /// Whether there is a batch whose numbers are fixed: it is being saved, or has to be tried again.
    pub(crate) fn is_out(&self) -> bool {
        self.content().out.is_some()
    }

    /// Whether [`SaveSlot::freeze`] would give something.
    pub(crate) fn is_ready(&self) -> bool {
        let content = self.content();
        match content.out {
            Some(Out::Handed(..)) => false,
            Some(Out::Returned(_)) => true,
            None => !content.held && !content.pending.is_empty(),
        }
    }

    pub(crate) fn push(&self, group: Group) {
        let mut content = self.content();
        content.count(&group);
        content.pending.push_back(group);
    }

    /// Takes the outcome of the batch that is out. Any other outcome changes nothing.
    pub(crate) fn settle(&self, outcome: &BatchOutcome) -> Settled {
        let mut content = self.content();
        match content.out.take() {
            Some(Out::Handed(batch, _)) if Arc::ptr_eq(&batch, &outcome.batch) => {
                content.settle(batch, outcome.result)
            }
            other => {
                content.out = other;
                Settled::Ignored
            }
        }
    }

    /// When the oldest of all unsaved updates was taken.
    pub(crate) fn oldest(&self) -> Option<Instant> {
        let content = self.content();
        let out = content
            .out
            .as_ref()
            .and_then(|out| out.batch().groups.first());
        out.or(content.pending.front()).map(|group| group.taken_at)
    }

    /// Everything unsaved, in order.
    pub(crate) fn rows(&self) -> Vec<Row> {
        let content = self.content();
        let out = content.out.iter().flat_map(|out| out.batch().rows());
        let pending = content.pending.iter().flat_map(|group| &group.rows);
        out.chain(pending).cloned().collect()
    }

    /// Begins again with the notes that the database has, and returns them as they are after everything
    /// that is in here.
    pub(crate) fn reload_notes(&self, stored: &[Note]) -> NoteBook {
        let mut content = self.content();
        let content = &mut *content;
        let mut book = NoteBook::new(stored);
        let out = content.out.iter().flat_map(|out| &out.batch().groups);
        // They may be stored already, and then this changes nothing.
        book.follow(out.flat_map(|group| &group.notes));
        let mut last = book.clone();
        last.follow(content.pending.iter().flat_map(|group| &group.notes));
        content.notes = book;
        last
    }

    /// Every text that something in here says was lost, as it was then.
    pub(crate) fn lost_texts(&self) -> Vec<Remains> {
        let content = self.content();
        let out = content.out.iter().flat_map(|out| &out.batch().groups);
        let steps = out.chain(&content.pending).flat_map(|group| &group.notes);
        let new = steps.filter_map(|step| match step {
            NoteStep::New(_, text) => Some(text.clone()),
            NoteStep::Less(..) | NoteStep::Gone(_) => None,
        });
        new.collect()
    }

    /// Leaves these steps for the save that stores the entry `seq`, or for the next one after it: what is out
    /// cannot be changed. Gives them back if nothing waits.
    pub(crate) fn add_notes(&self, seq: LogSeq, steps: Vec<NoteStep>) -> Option<Vec<NoteStep>> {
        let mut content = self.content();
        let has_it = |group: &Group| group.rows.last().is_some_and(|row| row.seq >= seq);
        let Some(at) = content.pending.iter().position(has_it) else {
            return Some(steps);
        };
        let mut group = content.pending.remove(at)?;
        content.discount(&group);
        group.notes.extend(steps);
        content.count(&group);
        content.pending.insert(at, group);
        None
    }

    /// The memory that all of this takes. A note that is open for longer is here as the database has it.
    pub(crate) fn held(&self) -> usize {
        let content = self.content();
        let out = content.out.as_ref().map(|out| out.batch().after.bytes());
        let room = content.pending.capacity() * size_of::<Group>();
        content.unsaved.bytes + room + content.notes.bytes() + out.unwrap_or(0)
    }

    /// Stops or allows handing out new batches.
    pub(crate) fn hold(&self, held: bool) {
        self.content().held = held;
    }

    /// Gives everything that waits new numbers after `last`, and returns the last one given. The
    /// numbers of a batch that is out are fixed, so these come after it.
    pub(crate) fn renumber(&self, last: LogSeq) -> LogSeq {
        let mut content = self.content();
        let out = content
            .out
            .as_ref()
            .and_then(|out| out.batch().rows().last());
        let mut last = out.map_or(last, |row| row.seq.max(last));
        for group in &mut content.pending {
            group.first = last.plus(1);
            for row in &mut group.rows {
                last = last.plus(1);
                row.seq = last;
            }
        }
        last
    }

    /// Leaves out the group with the entry `seq`. `None` if that is in the batch that is out, whose end
    /// has to be waited for. What the group was to say about its client id is said by the next one.
    pub(crate) fn remove(&self, seq: LogSeq) -> Option<Group> {
        let mut content = self.content();
        let has_it = |group: &Group| group.rows.iter().any(|row| row.seq == seq);
        let index = content.pending.iter().position(has_it)?;
        let mut group = content.pending.remove(index)?;
        content.discount(&group);
        if let Some(row) = group.client {
            let writes = |group: &&mut Group| {
                let mut rows = group.rows.iter();
                rows.any(|other| other.origin.writer == row.client)
            };
            if let Some(next) = content.pending.iter_mut().find(writes) {
                next.client = group.client.take();
            }
        }
        Some(group)
    }

    /// Forgets everything, because the page is gone or has a new document.
    pub(crate) fn clear(&self) -> Vec<EditTicket> {
        let content = std::mem::take(&mut *self.content());
        let out = content.out.iter().flat_map(|out| &out.batch().groups);
        let groups = out.chain(&content.pending);
        groups.filter_map(|group| group.ticket).collect()
    }
}

impl Content {
    fn count(&mut self, group: &Group) {
        let size = Unsaved::of(group);
        self.unsaved.add(size);
        if let Some(account) = group.account {
            self.shares.entry(account).or_default().add(size);
        }
    }

    fn discount(&mut self, group: &Group) {
        let size = Unsaved::of(group);
        self.unsaved.take(size);
        let Some(account) = group.account else {
            return;
        };
        if let Some(share) = self.shares.get_mut(&account) {
            share.take(size);
            if *share == Unsaved::default() {
                self.shares.remove(&account);
            }
        }
    }

    fn settle(&mut self, batch: Arc<Batch>, result: SaveResult) -> Settled {
        match result {
            SaveResult::Saved => {
                batch.groups.iter().for_each(|group| self.discount(group));
                Settled::Stored(StoredBatch(batch))
            }
            SaveResult::Locked | SaveResult::Failed | SaveResult::Unclear => {
                self.out = Some(Out::Returned(batch));
                Settled::Again
            }
            SaveResult::Conflict => {
                for group in batch.groups.iter().rev() {
                    self.pending.push_front(group.clone());
                }
                Settled::Conflict
            }
            SaveResult::Gone => Settled::Ended(CloseReason::Gone),
            SaveResult::Replaced => Settled::Ended(CloseReason::StartedOver),
            SaveResult::Damaged => Settled::Ended(CloseReason::Unreadable),
        }
    }
}

#[cfg(test)]
#[path = "slot_tests.rs"]
mod tests;
