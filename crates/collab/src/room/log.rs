//! The numbers of a room's entries: which are given, and which are stored.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Instant;

use zettel_api::{BodyPoint, UserId};

use super::io::OpenBody;
use crate::batch::{
    BatchOutcome, Brings, ClientRow, EditTicket, Group, Origin, Receipt, Row, Settled, StoredBatch,
    StoredRow, Through, Unsaved,
};
use crate::note::NoteStep;
use crate::policy::Policy;
use crate::position::{LogEntry, LogSeq, Position, WriterEpoch};
use crate::slot::SaveSlot;
use crate::update::OriginalUpdate;

/// Everything up to this entry is in the database. Only opening a page and finishing a batch make
/// one, and nobody is told "Saved" without it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stored(LogSeq);

impl Stored {
    pub(crate) fn covers(self, seq: LogSeq) -> bool {
        seq <= self.0
    }

    pub(crate) fn seq(self) -> LogSeq {
        self.0
    }

    #[cfg(test)]
    pub(crate) fn for_test(seq: u32) -> Self {
        Self(LogSeq::new(seq))
    }
}

/// A row without its number.
pub(crate) struct NewRow {
    pub(crate) update: OriginalUpdate,
    pub(crate) author: Option<UserId>,
    pub(crate) through: Option<Through>,
    pub(crate) brings: Brings,
    pub(crate) origin: Origin,
}

/// What is saved together with the rows of a group.
#[derive(Default)]
pub(crate) struct Along {
    pub(crate) client: Option<ClientRow>,
    pub(crate) notes: Vec<NoteStep>,
    pub(crate) ticket: Option<EditTicket>,
    pub(crate) receipt: Option<Arc<Receipt>>,
    pub(crate) account: Option<UserId>,
}

/// The newest stored entries, for those who are just catching up.
#[derive(Debug, Default)]
struct Tail {
    rows: VecDeque<StoredRow>,
    bytes: usize,
}

impl Tail {
    fn push(&mut self, row: StoredRow, policy: &Policy) {
        self.bytes += row.update.as_bytes().len();
        self.rows.push_back(row);
        while self.bytes > policy.tail_bytes || self.rows.len() > policy.tail_rows {
            let Some(oldest) = self.rows.pop_front() else {
                return;
            };
            self.bytes -= oldest.update.as_bytes().len();
        }
    }

    fn has(&self, update: &[u8]) -> bool {
        self.rows.iter().any(|row| row.update.as_bytes() == update)
    }

    /// All entries after `seq`, if the first of them is still here.
    fn after(&self, seq: LogSeq) -> Option<Vec<StoredRow>> {
        let next = seq.plus(1);
        let start = self.rows.iter().position(|row| row.seq == next)?;
        Some(self.rows.iter().skip(start).cloned().collect())
    }
}

#[derive(Debug)]
pub(crate) struct Log {
    writer: WriterEpoch,
    /// The last entry that was there when the page was loaded.
    base: Position,
    stored: Stored,
    /// The last number given.
    head: LogSeq,
    slot: Arc<SaveSlot>,
    tail: Tail,
}

impl Log {
    pub(crate) fn new(body: &OpenBody, policy: &Policy) -> Self {
        let last = body.last;
        Self {
            writer: body.writer,
            base: Position::new(body.body.generation, last),
            stored: Stored(last.seq),
            head: last.seq,
            slot: Arc::new(SaveSlot::new(body.body, policy)),
            tail: Tail::default(),
        }
    }

    pub(crate) fn stored(&self) -> Stored {
        self.stored
    }

    pub(crate) fn head(&self) -> LogSeq {
        self.head
    }

    pub(crate) fn slot(&self) -> &Arc<SaveSlot> {
        &self.slot
    }

    /// The memory that it takes, with what waits to be saved.
    pub(crate) fn held(&self) -> usize {
        let rows = self.tail.rows.capacity();
        self.slot.held() + self.tail.bytes + rows * Unsaved::PER_ROW
    }

    pub(crate) fn is_all_stored(&self) -> bool {
        self.slot.is_empty()
    }

    /// Whether the room took just these bytes before, and has them stored or waiting to be. Of what
    /// is stored only the newest entries are looked at.
    pub(crate) fn has(&self, update: &OriginalUpdate) -> bool {
        let bytes = update.as_bytes();
        let is_waiting = || {
            self.slot
                .rows()
                .iter()
                .any(|row| row.update.as_bytes() == bytes)
        };
        self.tail.has(bytes) || is_waiting()
    }

    /// Names an entry that this room loaded last or wrote itself.
    pub(crate) fn point(&self, seq: LogSeq) -> BodyPoint {
        let ours = Position {
            seq,
            writer: self.writer,
            ..self.base
        };
        let is_base = seq == self.base.seq;
        if is_base { self.base } else { ours }.into()
    }

    pub(crate) fn stored_point(&self) -> BodyPoint {
        self.point(self.stored.0)
    }

    /// Gives the rows their numbers and leaves them for the next save, which stores all of them or
    /// none. Returns the last number given.
    pub(crate) fn append(&mut self, rows: Vec<NewRow>, along: Along, now: Instant) -> LogSeq {
        let first = self.head.plus(1);
        let numbered = |new: NewRow| {
            self.head = self.head.plus(1);
            Row {
                seq: self.head,
                update: new.update,
                author: new.author,
                through: new.through,
                brings: new.brings,
                origin: new.origin,
            }
        };
        let rows = rows.into_iter().map(numbered).collect();
        self.slot.push(Group {
            first,
            rows,
            client: along.client,
            notes: along.notes,
            ticket: along.ticket,
            receipt: along.receipt,
            account: along.account,
            taken_at: now,
        });
        self.head
    }

    /// Has these steps saved with the entry `seq`, or soon after it.
    pub(crate) fn add_notes(&mut self, seq: LogSeq, steps: Vec<NoteStep>, now: Instant) {
        if let Some(steps) = self.slot.add_notes(seq, steps) {
            let along = Along {
                notes: steps,
                ..Along::default()
            };
            self.append(Vec::new(), along, now);
        }
    }

    pub(crate) fn settle(&mut self, outcome: &BatchOutcome, policy: &Policy) -> Settled {
        let settled = self.slot.settle(outcome);
        if let Settled::Stored(batch) = &settled {
            self.advance(batch, policy);
        }
        settled
    }

    fn advance(&mut self, batch: &StoredBatch, policy: &Policy) {
        for row in batch.rows() {
            self.stored = Stored(row.seq);
            self.tail.push(row, policy);
        }
    }

    /// Goes on after what the database really has. What is not saved gets new numbers, which nobody
    /// has heard of yet.
    pub(crate) fn rebase(&mut self, last: LogEntry) {
        self.base = Position::new(self.base.generation, last);
        self.stored = Stored(last.seq);
        self.tail = Tail::default();
        self.head = self.slot.renumber(last.seq);
    }

    /// Whether the table has entries that this room cannot know: they have numbers that it has not given yet.
    pub(crate) fn is_passed_by(&self, point: BodyPoint) -> bool {
        let has = Position::from(point);
        has.generation == self.base.generation && has.seq > self.head
    }

    /// The entries for somebody who has everything up to `point`. `None` if some are missing here,
    /// or if the point is from another timeline: then the table has to answer.
    pub(crate) fn since(&self, point: BodyPoint) -> Option<Vec<StoredRow>> {
        let has = Position::from(point);
        if has.generation != self.base.generation {
            return None;
        }
        if has.seq > self.stored.0 {
            // The table was read after a commit that this room has not heard of yet.
            let is_ours = has.writer == self.writer && has.seq <= self.head;
            return is_ours.then(Vec::new);
        }
        let is_known = has.seq < self.base.seq || self.point(has.seq) == point;
        match is_known {
            true if self.stored.covers(has.seq.plus(1)) => self.tail.after(has.seq),
            true => Some(Vec::new()),
            false => None,
        }
    }
}
