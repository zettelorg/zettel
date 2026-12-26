//! What has been taken and is not saved yet, and in which pieces it is saved.
//!
//! The room fills a [`SaveSlot`], the server's saver empties it, each at its own pace. The slot is
//! the only place that turns taken updates into stored ones, and it does so only for the very batch
//! that was handed out.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use zettel_api::{PageId, UserId, WorkspaceId};
use zettel_doc::engine::{ClientId, UnseenText};

use crate::close::CloseReason;
use crate::policy::Policy;
use crate::position::{Generation, LogSeq};
use crate::update::{OriginalUpdate, StoredUpdate};

/// One connection. The server never gives out the same twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PeerId(pub u64);

/// An edit of the server itself that somebody waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EditTicket(pub u64);

/// Which document of which page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BodyId {
    pub workspace: WorkspaceId,
    pub page: PageId,
    pub generation: Generation,
}

/// An entry for the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub seq: LogSeq,
    pub update: OriginalUpdate,
    /// `None` is the server itself.
    pub author: Option<UserId>,
    pub(crate) origin: Origin,
}

/// Where the bytes of a row come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Origin {
    /// Under which client id they add something.
    pub(crate) writer: ClientId,
    /// The socket that has it already.
    pub(crate) peer: Option<PeerId>,
}

/// Which text was found to be deleted unseen: the client that wrote it, and the clock of its first
/// character.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NoteKey {
    pub client: ClientId,
    pub clock: u64,
}

/// Text that was deleted unseen and is not on the page again yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    /// It stays the same when the text gets shorter, because its author has deleted a part of it.
    pub key: NoteKey,
    pub text: UnseenText,
}

impl From<UnseenText> for Note {
    fn from(text: UnseenText) -> Self {
        let key = NoteKey {
            client: text.client,
            clock: text.clock(),
        };
        Self { key, text }
    }
}

/// What a batch does to a note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoteChange {
    /// Remember this text, in place of what was remembered under its key.
    Keep(Note),
    /// It is on the page again.
    Forget(NoteKey),
}

impl NoteChange {
    pub(crate) fn key(&self) -> NoteKey {
        match self {
            Self::Keep(note) => note.key,
            Self::Forget(key) => *key,
        }
    }
}

/// Whose a client id is, from its first update on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientRow {
    pub client: ClientId,
    pub account: UserId,
}

/// What has to be saved together: an update with everything that follows from it, or all the edits
/// of one change by the server.
#[derive(Debug, Clone)]
pub(crate) struct Group {
    /// The number of its first row, or of the next one that comes if it has none.
    pub(crate) first: LogSeq,
    pub(crate) rows: Vec<Row>,
    pub(crate) client: Option<ClientRow>,
    pub(crate) notes: Vec<NoteChange>,
    pub(crate) ticket: Option<EditTicket>,
    pub(crate) taken_at: Instant,
}

impl Group {
    fn bytes(&self) -> usize {
        let rows = self.rows.iter().map(|row| row.update.as_bytes().len());
        rows.sum()
    }
}

/// What one transaction stores for one page. Its content never changes: when it is not known
/// whether it was stored, the same bytes go again under the same numbers.
#[derive(Debug)]
pub struct Batch {
    body: BodyId,
    /// The number of the first row. There can be none, and then only notes are settled.
    first: LogSeq,
    groups: Vec<Group>,
}

impl Batch {
    #[must_use]
    pub fn body(&self) -> BodyId {
        self.body
    }

    /// The number its first row has, or would have.
    #[must_use]
    pub fn first(&self) -> LogSeq {
        self.first
    }

    /// In the order of their numbers, without a gap.
    pub fn rows(&self) -> impl Iterator<Item = &Row> {
        self.groups.iter().flat_map(|group| &group.rows)
    }

    /// The client ids that write for the first time.
    pub fn clients(&self) -> impl Iterator<Item = ClientRow> {
        self.groups.iter().filter_map(|group| group.client)
    }

    /// What becomes of each note that this batch changes, once and in the end, whatever happened to it
    /// on the way.
    pub fn notes(&self) -> impl Iterator<Item = &NoteChange> {
        let changes = self.groups.iter().flat_map(|group| &group.notes);
        let last: BTreeMap<_, _> = changes.map(|change| (change.key(), change)).collect();
        last.into_values()
    }

    #[must_use]
    pub fn bytes(&self) -> usize {
        self.groups.iter().map(Group::bytes).sum()
    }

    /// Says how saving this batch ended.
    #[must_use]
    pub fn ended(self: &Arc<Self>, result: SaveResult) -> BatchOutcome {
        BatchOutcome {
            batch: Arc::clone(self),
            result,
        }
    }
}

/// How saving one page ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SaveResult {
    /// **The commit was answered**, or exactly these rows were found in the log. Nothing else may be
    /// called this: people are told "Saved".
    Saved,
    /// Somebody else had the page locked.
    Locked,
    /// Nothing was stored.
    Failed,
    /// Nobody knows whether it was stored.
    Unclear,
    /// Other rows have these numbers.
    Conflict,
    /// The page is gone.
    Gone,
    /// The page has a new document.
    Replaced,
    /// The stored body cannot be read.
    Damaged,
}

/// How saving a batch ended. Only the batch itself makes one.
#[derive(Debug, Clone)]
pub struct BatchOutcome {
    batch: Arc<Batch>,
    result: SaveResult,
}

impl BatchOutcome {
    #[must_use]
    pub fn result(&self) -> SaveResult {
        self.result
    }
}

/// What an outcome means for the room.
#[derive(Debug)]
pub(crate) enum Settled {
    /// It is about a batch that is not out.
    Ignored,
    Stored(StoredBatch),
    /// The same batch has to go again.
    Again,
    Conflict,
    Ended(CloseReason),
}

/// A batch that is in the database. There is no way to one but [`SaveSlot::settle`], and no other way
/// to turn the updates in it into ones that may be shown and confirmed.
#[derive(Debug)]
pub(crate) struct StoredBatch(Arc<Batch>);

impl StoredBatch {
    pub(crate) fn rows(&self) -> impl Iterator<Item = StoredRow> {
        self.0.rows().map(|row| StoredRow {
            seq: row.seq,
            peer: row.origin.peer,
            update: row.update.stored(),
        })
    }

    /// Who waits for which entry.
    pub(crate) fn tickets(&self) -> impl Iterator<Item = (EditTicket, LogSeq)> {
        let groups = self.0.groups.iter();
        groups.filter_map(|group| Some((group.ticket?, group.rows.last()?.seq)))
    }
}

/// A row that is in the database.
#[derive(Debug, Clone)]
pub(crate) struct StoredRow {
    pub(crate) seq: LogSeq,
    /// The socket that has it already.
    pub(crate) peer: Option<PeerId>,
    pub(crate) update: StoredUpdate,
}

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
    pending_bytes: usize,
    out: Option<Out>,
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
        let batch = Batch {
            body: self.body,
            first,
            groups,
        };
        content.pending_bytes -= batch.bytes();
        Some(batch)
    }

    /// Bytes of updates that were taken and are not known to be stored.
    #[must_use]
    pub fn unsaved_bytes(&self) -> usize {
        let content = self.content();
        let out = content.out.as_ref().map_or(0, |out| out.batch().bytes());
        content.pending_bytes + out
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        let content = self.content();
        content.out.is_none() && content.pending.is_empty()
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
        content.pending_bytes += group.bytes();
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

    /// What the groups that are not saved do to notes, in order.
    pub(crate) fn note_changes(&self) -> Vec<NoteChange> {
        let content = self.content();
        let out = content.out.iter().flat_map(|out| &out.batch().groups);
        let groups = out.chain(&content.pending);
        groups.flat_map(|group| &group.notes).cloned().collect()
    }

    /// Stops or allows handing out new batches.
    pub(crate) fn hold(&self, held: bool) {
        self.content().held = held;
    }

    /// Gives everything that waits new numbers after `last`, and returns the last one given. Only
    /// while no batch is out, since the numbers of that one are fixed.
    pub(crate) fn renumber(&self, last: LogSeq) -> LogSeq {
        let mut last = last;
        for group in &mut self.content().pending {
            group.first = last.plus(1);
            for row in &mut group.rows {
                last = last.plus(1);
                row.seq = last;
            }
        }
        last
    }

    /// Leaves out the group with the entry `seq`. `None` while a batch is out: the numbers after it
    /// would no longer fit.
    pub(crate) fn remove(&self, seq: LogSeq) -> Option<Group> {
        let mut content = self.content();
        if content.out.is_some() {
            return None;
        }
        let has_it = |group: &Group| group.rows.iter().any(|row| row.seq == seq);
        let index = content.pending.iter().position(has_it)?;
        let group = content.pending.remove(index)?;
        content.pending_bytes -= group.bytes();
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
    fn settle(&mut self, batch: Arc<Batch>, result: SaveResult) -> Settled {
        match result {
            SaveResult::Saved => Settled::Stored(StoredBatch(batch)),
            SaveResult::Locked | SaveResult::Failed | SaveResult::Unclear => {
                self.out = Some(Out::Returned(batch));
                Settled::Again
            }
            SaveResult::Conflict => {
                self.pending_bytes += batch.bytes();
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
