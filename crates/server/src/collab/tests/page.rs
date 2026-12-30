//! What is stored of one page, and what becomes of a batch for it.

use std::collections::BTreeMap;

use axum::body::Bytes;
use uuid::Uuid;
use zettel_api::UserId;
use zettel_collab::{
    Batch, Generation, LogEntry, LogSeq, Note, NoteChange, NoteKey, Position, SaveResult,
    StoredBody, StoredUpdate, WriterEpoch,
};
use zettel_db::body::{DamagedBody, NewBody, NewRevision, Projection};
use zettel_doc::engine::ClientId;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::collab) struct Row {
    pub(in crate::collab) data: Bytes,
    pub(in crate::collab) author: Option<UserId>,
    pub(in crate::collab) writer: WriterEpoch,
}

/// What is stored of one page.
#[derive(Debug, Clone)]
pub(in crate::collab) struct Page {
    pub(in crate::collab) generation: Generation,
    pub(in crate::collab) snapshot: Option<Bytes>,
    pub(in crate::collab) snapshot_at: LogEntry,
    pub(in crate::collab) rows: BTreeMap<u32, Row>,
    pub(in crate::collab) owners: BTreeMap<ClientId, UserId>,
    pub(in crate::collab) notes: BTreeMap<NoteKey, Note>,
    pub(in crate::collab) damage: Option<DamagedBody>,
    pub(in crate::collab) projections: Vec<Projection>,
    pub(in crate::collab) revisions: Vec<NewRevision>,
    /// Another transaction has it.
    pub(in crate::collab) is_locked: bool,
    pub(in crate::collab) is_gone: bool,
    /// Whoever reads the log finds nothing after this entry, though it was there a moment ago.
    pub(in crate::collab) cleaned_after: Option<u32>,
    /// How often it was read for a room.
    pub(in crate::collab) opened: usize,
}

impl Page {
    pub(super) fn new() -> Self {
        Self {
            generation: Generation::new(1),
            snapshot: None,
            snapshot_at: LogEntry {
                seq: LogSeq::START,
                writer: WriterEpoch(Uuid::from_u128(99)),
            },
            rows: BTreeMap::new(),
            owners: BTreeMap::new(),
            notes: BTreeMap::new(),
            damage: None,
            projections: Vec::new(),
            revisions: Vec::new(),
            is_locked: false,
            is_gone: false,
            cleaned_after: None,
            opened: 0,
        }
    }

    pub(in crate::collab) fn last(&self) -> LogEntry {
        let last = self.rows.last_key_value();
        let last = last.map(|(seq, row)| LogEntry {
            seq: LogSeq::new(*seq),
            writer: row.writer,
        });
        last.filter(|last| last.seq > self.snapshot_at.seq)
            .unwrap_or(self.snapshot_at)
    }

    pub(in crate::collab) fn content(&self) -> StoredBody {
        let log = self.rows.range(self.snapshot_at.seq.get() + 1..);
        let log = log.map(|(_, row)| StoredUpdate::from_log(row.data.clone()));
        StoredBody {
            snapshot: self.snapshot.clone(),
            log: log.collect(),
        }
    }

    /// The page has a new document from now on.
    pub(super) fn start_over(&mut self, new: NewBody, writer: WriterEpoch) -> Position {
        let start = LogEntry {
            seq: LogSeq::START,
            writer,
        };
        *self = Self {
            generation: Generation::new(self.generation.get() + 1),
            snapshot: Some(new.snapshot.into_bytes().into()),
            snapshot_at: start,
            revisions: std::mem::take(&mut self.revisions),
            ..Self::new()
        };
        Position::new(self.generation, start)
    }

    /// Why nothing can be saved here now, if so.
    fn objection(&self, batch: &Batch) -> Option<SaveResult> {
        if self.is_gone {
            Some(SaveResult::Gone)
        } else if self.is_locked {
            Some(SaveResult::Locked)
        } else if batch.body().generation != self.generation {
            Some(SaveResult::Replaced)
        } else {
            self.damage.map(|_| SaveResult::Damaged)
        }
    }

    pub(super) fn save(&mut self, batch: &Batch, writer: WriterEpoch) -> SaveResult {
        if let Some(objection) = self.objection(batch) {
            return objection;
        }
        let rows = batch.rows().map(|row| {
            let data = Bytes::copy_from_slice(row.update.as_bytes());
            let author = row.author;
            let new = Row {
                data,
                author,
                writer,
            };
            (row.seq.get(), new)
        });
        let rows: BTreeMap<_, _> = rows.collect();
        let there = rows.keys().filter_map(|seq| self.rows.get(seq));
        if there.count() > 0 {
            // From an attempt whose answer was lost, or by somebody else.
            let is_repeated = rows
                .iter()
                .all(|(seq, new)| self.rows.get(seq) == Some(new));
            return if is_repeated {
                SaveResult::Saved
            } else {
                SaveResult::Conflict
            };
        }
        if !rows.is_empty() && batch.first().get() != self.last().seq.get() + 1 {
            return SaveResult::Conflict;
        }
        self.write(batch, rows);
        SaveResult::Saved
    }

    fn write(&mut self, batch: &Batch, rows: BTreeMap<u32, Row>) {
        self.rows.extend(rows);
        for client in batch.clients() {
            self.owners.entry(client.client).or_insert(client.account);
        }
        for change in batch.notes() {
            match change {
                NoteChange::Keep(note) => drop(self.notes.insert(note.key, note.clone())),
                NoteChange::Forget(key) => drop(self.notes.remove(key)),
            }
        }
    }
}
