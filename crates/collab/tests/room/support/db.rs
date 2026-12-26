//! What Postgres holds of one page, with the rules of the statements that save it.

use std::collections::BTreeMap;
use std::time::Duration;

use bytes::Bytes;
use uuid::Uuid;
use zettel_api::{BodyPoint, PageId, UserId, WorkspaceId};
use zettel_collab::{
    Batch, BodyId, Generation, LogEntry, LogSeq, LogView, Note, NoteChange, NoteKey, OpenBody,
    Position, SaveResult, SettledSoFar, StoredBody, StoredUpdate, WriterEpoch,
};
use zettel_doc::engine::{ClientId, DocEngine, OctoEngine, Snapshot};

use super::load;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) data: Bytes,
    pub(crate) author: Option<UserId>,
    pub(crate) writer: WriterEpoch,
}

#[derive(Debug, Clone)]
pub(crate) struct Db {
    /// Which server may write.
    pub(crate) epoch: WriterEpoch,
    pub(crate) generation: Generation,
    pub(crate) snapshot: Option<Bytes>,
    pub(crate) snapshot_seq: u32,
    pub(crate) snapshot_writer: WriterEpoch,
    pub(crate) rows: BTreeMap<u32, Row>,
    /// Entries that were stored and then cleaned away. No query finds them.
    cleaned: BTreeMap<u32, Row>,
    pub(crate) owners: BTreeMap<ClientId, UserId>,
    pub(crate) notes: BTreeMap<NoteKey, Note>,
    pub(crate) projected: u32,
    pub(crate) revised: Option<u32>,
}

impl Db {
    pub(crate) fn new() -> Self {
        Self {
            epoch: WriterEpoch(Uuid::from_u128(1)),
            generation: Generation::new(1),
            snapshot: None,
            snapshot_seq: 0,
            snapshot_writer: WriterEpoch(Uuid::from_u128(99)),
            rows: BTreeMap::new(),
            cleaned: BTreeMap::new(),
            owners: BTreeMap::new(),
            notes: BTreeMap::new(),
            projected: 0,
            revised: None,
        }
    }

    /// Another server starts, or the same one again.
    pub(crate) fn take_over(&mut self, epoch: u128) {
        self.epoch = WriterEpoch(Uuid::from_u128(epoch));
    }

    /// The last entry.
    pub(crate) fn last(&self) -> u32 {
        let last = self.rows.last_key_value().map_or(0, |(seq, _)| *seq);
        last.max(self.snapshot_seq)
    }

    fn writer_of(&self, seq: u32) -> Option<WriterEpoch> {
        let row = self.rows.get(&seq).map(|row| row.writer);
        row.or((seq == self.snapshot_seq).then_some(self.snapshot_writer))
    }

    pub(crate) fn point(&self, seq: u32) -> BodyPoint {
        Position {
            generation: self.generation,
            seq: LogSeq::new(seq),
            writer: self.writer_of(seq).unwrap(),
        }
        .into()
    }

    /// Every entry of this timeline that was ever stored.
    pub(crate) fn history(&self) -> impl Iterator<Item = (&u32, &Row)> {
        self.cleaned.iter().chain(&self.rows)
    }

    /// Whether this state was ever stored.
    pub(crate) fn has_point(&self, point: BodyPoint) -> bool {
        let Position {
            generation,
            seq,
            writer,
        } = point.into();
        let is_start = seq.get() == self.snapshot_seq && writer == self.snapshot_writer;
        let mut history = self.history();
        let is_entry = history.any(|(entry, row)| *entry == seq.get() && row.writer == writer);
        generation == self.generation && (is_start || is_entry || seq == LogSeq::START)
    }

    pub(crate) fn body_id(&self) -> BodyId {
        BodyId {
            workspace: WorkspaceId(Uuid::from_u128(1)),
            page: PageId(Uuid::from_u128(2)),
            generation: self.generation,
        }
    }

    pub(crate) fn content(&self) -> StoredBody {
        let log = self.rows.range(self.snapshot_seq + 1..);
        StoredBody {
            snapshot: self.snapshot.clone(),
            log: log
                .map(|(_, row)| StoredUpdate::from_log(row.data.clone()))
                .collect(),
        }
    }

    pub(crate) fn open_body(&self) -> OpenBody {
        let last = self.last();
        OpenBody {
            body: self.body_id(),
            content: self.content(),
            last: LogEntry {
                seq: LogSeq::new(last),
                writer: self.writer_of(last).unwrap(),
            },
            writer: self.epoch,
            settled: SettledSoFar {
                projected: LogSeq::new(self.projected),
                revised: self.revised.map(|seq| (LogSeq::new(seq), Duration::ZERO)),
            },
            notes: self.notes.values().cloned().collect(),
        }
    }

    pub(crate) fn document(&self) -> OctoEngine {
        load(&self.content())
    }

    /// The statements of one save, in one transaction.
    pub(crate) fn save(&mut self, batch: &Batch, epoch: WriterEpoch) -> SaveResult {
        assert_eq!(epoch, self.epoch, "a server that was replaced cannot save");
        if batch.body().generation != self.generation {
            return SaveResult::Replaced;
        }
        if self.snapshot_seq >= batch.first().get() {
            return SaveResult::Replaced;
        }
        let row = |row: &zettel_collab::Row| Row {
            data: Bytes::copy_from_slice(row.update.as_bytes()),
            author: row.author,
            writer: epoch,
        };
        let rows: Vec<_> = batch.rows().map(|new| (new.seq.get(), row(new))).collect();
        let there = rows.iter().filter_map(|(seq, _)| self.rows.get(seq));
        let there: Vec<_> = there.collect();
        // Rows that are there already came with their notes. Those may have changed since.
        let is_repeated =
            !there.is_empty() && there.iter().copied().eq(rows.iter().map(|(_, row)| row));
        if !there.is_empty() && !is_repeated {
            return SaveResult::Conflict;
        }
        if let Some((first, _)) = rows.first() {
            assert!(*first <= self.last() + 1, "a hole before entry {first}");
        }
        for client in batch.clients() {
            let owner = *self.owners.entry(client.client).or_insert(client.account);
            assert_eq!(owner, client.account, "one id, two accounts");
        }
        for change in batch.notes().filter(|_| !is_repeated) {
            match change {
                NoteChange::Keep(note) => self.notes.insert(note.key, note.clone()),
                NoteChange::Forget(key) => self.notes.remove(key),
            };
        }
        self.rows.extend(rows);
        SaveResult::Saved
    }

    /// What the log says about a point.
    pub(crate) fn view(&self, point: BodyPoint) -> LogView {
        let seq = Position::from(point).seq.get();
        LogView {
            generation: self.generation,
            last: LogSeq::new(self.last()),
            snapshot: LogEntry {
                seq: LogSeq::new(self.snapshot_seq),
                writer: self.snapshot_writer,
            },
            entry: self.rows.get(&seq).map(|row| row.writer),
            rest_is_there: (seq + 1..=self.last()).all(|seq| self.rows.contains_key(&seq)),
        }
    }

    /// Stores a snapshot of everything there is.
    pub(crate) fn compact(&mut self) {
        let last = self.last();
        let snapshot: Snapshot = self.document().encode_snapshot().unwrap();
        self.snapshot_writer = self.writer_of(last).unwrap();
        self.snapshot = Some(snapshot.into_bytes().into());
        self.snapshot_seq = last;
    }

    /// Deletes the entries that the snapshot covers.
    pub(crate) fn clean(&mut self) {
        let kept = self.rows.split_off(&(self.snapshot_seq + 1));
        self.cleaned.extend(std::mem::replace(&mut self.rows, kept));
    }

    /// Gives the page a new document. `false` when it has moved on since `from`, or when there is text to put
    /// back.
    pub(crate) fn start_over(&mut self, from: BodyPoint, snapshot: Snapshot) -> bool {
        if self.point(self.last()) != from || !self.notes.is_empty() {
            return false;
        }
        *self = Self {
            epoch: self.epoch,
            generation: Generation::new(self.generation.get() + 1),
            snapshot: Some(snapshot.into_bytes().into()),
            snapshot_writer: self.epoch,
            ..Self::new()
        };
        true
    }
}
