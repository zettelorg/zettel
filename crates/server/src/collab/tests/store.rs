//! The bodies of pages in memory, with every way in which a database can fail.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use anyhow::anyhow;
use axum::body::Bytes;
use tokio::sync::watch;
use tokio::time::Instant;
use uuid::Uuid;
use zettel_api::{BodyPoint, PageId, UserId};
use zettel_collab::{
    Batch, BatchOutcome, Generation, LogEntry, LogSeq, LogView, Note, NoteChange, NoteKey,
    OpenBody, Position, SaveResult, SettledSoFar, StoredBody, StoredUpdate, WriterEpoch,
};
use zettel_db::body::{
    Behind, BodyRef, DamagedBody, LogPage, NewBody, NewRevision, NewSnapshot, Opened, Projection,
    ReadBody, Recovery, Restart, SaveError,
};
use zettel_db::{DbError, Scope};
use zettel_doc::engine::ClientId;

use crate::collab::{BodyStore, Stored};

/// What becomes of one save.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::collab) enum Fate {
    Stored,
    /// The same, after a while.
    Slow(Duration),
    /// The same, when [`FakeStore::let_go`] is called.
    Held,
    /// It is not stored, and nobody ever hears of it.
    Hangs,
    /// Nothing is stored, and the database says so.
    Fails,
    /// It is stored, and the answer is lost.
    AnswerLost,
    /// It is not stored, and nobody can tell.
    CommitLost,
    /// Another server writes there.
    Fenced,
    /// A bug.
    Panics,
}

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
    fn new() -> Self {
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

    fn save(&mut self, batch: &Batch, writer: WriterEpoch) -> SaveResult {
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

type Decide = Box<dyn FnMut(&Call) -> Fate + Send>;

/// One save, as it was asked for.
#[derive(Debug, Clone)]
pub(in crate::collab) struct Call {
    pub(in crate::collab) at: Instant,
    pub(in crate::collab) pages: Vec<PageId>,
    pub(in crate::collab) rows: usize,
    pub(in crate::collab) bytes: usize,
}

struct Inner {
    pages: BTreeMap<PageId, Page>,
    decide: Decide,
    calls: Vec<Call>,
    behind: Vec<Behind>,
    cleaned: u64,
}

/// Clones share the pages.
#[derive(Clone)]
pub(in crate::collab) struct FakeStore {
    epoch: WriterEpoch,
    inner: Arc<Mutex<Inner>>,
    /// While it is away, everything fails.
    is_away: Arc<watch::Sender<bool>>,
    /// Whether the answer is lost when a page gets a new document.
    loses_restarts: Arc<AtomicBool>,
    /// How long a part of the log is on its way after it was read.
    log_lag: Arc<Mutex<Duration>>,
    /// Reading waits while this is held back.
    reads: Arc<watch::Sender<bool>>,
    takes: Arc<Mutex<Duration>>,
    /// Whether saves that are held may go on.
    goes_on: Arc<watch::Sender<bool>>,
    /// How many read something at the moment.
    readers: Arc<AtomicUsize>,
}

/// Somebody reads, until this is dropped.
struct Reading<'a>(&'a AtomicUsize);

impl Drop for Reading<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

impl fmt::Debug for FakeStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("FakeStore")
    }
}

impl FakeStore {
    pub(in crate::collab) fn new() -> Self {
        Self {
            epoch: WriterEpoch(Uuid::from_u128(1)),
            inner: Arc::new(Mutex::new(Inner {
                pages: BTreeMap::new(),
                decide: Box::new(|_| Fate::Stored),
                calls: Vec::new(),
                behind: Vec::new(),
                cleaned: 0,
            })),
            is_away: Arc::new(watch::Sender::new(false)),
            loses_restarts: Arc::default(),
            log_lag: Arc::default(),
            reads: Arc::new(watch::Sender::new(true)),
            takes: Arc::default(),
            goes_on: Arc::new(watch::Sender::new(false)),
            readers: Arc::default(),
        }
    }

    /// The same pages, for the server that starts next.
    pub(in crate::collab) fn next_server(&self) -> Self {
        let WriterEpoch(before) = self.epoch;
        Self {
            epoch: WriterEpoch(Uuid::from_u128(before.as_u128() + 1)),
            ..self.clone()
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Decides about every save from now on.
    pub(in crate::collab) fn decide(&self, decide: impl FnMut(&Call) -> Fate + Send + 'static) {
        self.lock().decide = Box::new(decide);
    }

    pub(in crate::collab) fn go_away(&self, is_away: bool) {
        self.is_away.send_replace(is_away);
    }

    pub(in crate::collab) fn lose_restarts(&self) {
        self.loses_restarts.store(true, Ordering::Relaxed);
    }

    pub(in crate::collab) fn delay_log(&self, lag: Duration) {
        *self.log_lag.lock().unwrap() = lag;
    }

    pub(in crate::collab) fn hold_reads(&self, is_held: bool) {
        self.reads.send_replace(!is_held);
    }

    /// Everything but saving takes so long from now on.
    pub(in crate::collab) fn slow_down(&self, takes: Duration) {
        *self.takes.lock().unwrap() = takes;
    }

    /// Everything that was held is stored now.
    pub(in crate::collab) fn let_go(&self) {
        self.goes_on.send_replace(true);
    }

    /// How many connections reading takes at the moment.
    pub(in crate::collab) fn readers(&self) -> usize {
        self.readers.load(Ordering::Relaxed)
    }

    pub(in crate::collab) fn calls(&self) -> Vec<Call> {
        self.lock().calls.clone()
    }

    pub(in crate::collab) fn owe(&self, behind: Vec<Behind>) {
        self.lock().behind = behind;
    }

    pub(in crate::collab) fn cleaned(&self) -> u64 {
        self.lock().cleaned
    }

    /// Looks at a page, or changes it.
    pub(in crate::collab) fn page<T>(&self, page: PageId, look: impl FnOnce(&mut Page) -> T) -> T {
        look(self.lock().pages.entry(page).or_insert_with(Page::new))
    }

    fn reachable(&self) -> Result<(), DbError> {
        if *self.is_away.borrow() {
            Err(DbError::Unavailable(anyhow!("it is away")))
        } else {
            Ok(())
        }
    }

    async fn read<T>(
        &self,
        body: BodyRef,
        look: impl FnOnce(&mut Page) -> T,
    ) -> Result<T, DbError> {
        self.readers.fetch_add(1, Ordering::Relaxed);
        let _reading = Reading(&self.readers);
        // An error would mean that the store is gone.
        let _ = self.reads.subscribe().wait_for(|may| *may).await;
        let takes = *self.takes.lock().unwrap();
        if !takes.is_zero() {
            tokio::time::sleep(takes).await;
        }
        self.reachable()?;
        Ok(self.page(body.page_id(), look))
    }

    fn store(&self, batches: &[Arc<Batch>]) -> Vec<BatchOutcome> {
        let stored = batches.iter().map(|batch| {
            let result = self.page(batch.body().page, |page| page.save(batch, self.epoch));
            batch.ended(result)
        });
        stored.collect()
    }

    async fn save(&self, batches: Vec<Arc<Batch>>) -> Result<Vec<BatchOutcome>, SaveError> {
        let call = Call {
            at: Instant::now(),
            pages: batches.iter().map(|batch| batch.body().page).collect(),
            rows: batches.iter().map(|batch| batch.rows().count()).sum(),
            bytes: batches.iter().map(|batch| batch.bytes()).sum(),
        };
        let fate = {
            let mut inner = self.lock();
            let fate = (inner.decide)(&call);
            inner.calls.push(call);
            fate
        };
        self.reachable().map_err(SaveError::Failed)?;
        let lost = || SaveError::Unclear(DbError::OutcomeUnknown(anyhow!("no answer")));
        match fate {
            Fate::Stored => Ok(self.store(&batches)),
            Fate::Slow(time) => {
                tokio::time::sleep(time).await;
                Ok(self.store(&batches))
            }
            Fate::Hangs => std::future::pending().await,
            Fate::Held => {
                // An error would mean that the store is gone.
                let _ = self.goes_on.subscribe().wait_for(|goes_on| *goes_on).await;
                Ok(self.store(&batches))
            }
            Fate::Fails => Err(SaveError::Failed(DbError::Internal(anyhow!("it failed")))),
            Fate::AnswerLost => {
                self.store(&batches);
                Err(lost())
            }
            Fate::CommitLost => Err(lost()),
            Fate::Fenced => Err(SaveError::Fenced),
            Fate::Panics => panic!("a bug in saving"),
        }
    }
}

/// What a page can be opened as.
fn opened<T>(page: &Page, body: impl FnOnce() -> T) -> Opened<T> {
    match page.damage {
        _ if page.is_gone => Opened::Gone,
        Some(damage) => Opened::Damaged(damage),
        None => Opened::Body(body()),
    }
}

impl BodyStore for FakeStore {
    fn epoch(&self) -> WriterEpoch {
        self.epoch
    }

    fn body_bytes(&self, body: BodyRef) -> Stored<'_, usize> {
        Box::pin(self.read(body, |page| crate::collab::stored_bytes(&page.content())))
    }

    fn open_body(&self, body: BodyRef) -> Stored<'_, Opened<OpenBody>> {
        Box::pin(self.read(body, move |page| {
            page.opened += 1;
            let projected = page
                .projections
                .last()
                .map_or(LogSeq::START, |last| last.at.seq);
            let revised = page.revisions.last().map(|last| last.at.seq);
            opened(page, || OpenBody {
                body: body.at(page.generation),
                content: page.content(),
                last: page.last(),
                writer: self.epoch,
                settled: SettledSoFar {
                    projected,
                    revised: revised.map(|seq| (seq, Duration::ZERO)),
                },
                notes: page.notes.values().cloned().collect(),
            })
        }))
    }

    fn read_body(&self, body: BodyRef) -> Stored<'_, Opened<ReadBody>> {
        Box::pin(self.read(body, move |page| {
            opened(page, || ReadBody {
                body: body.at(page.generation),
                content: page.content(),
                last: page.last(),
            })
        }))
    }

    fn client_owner(
        &self,
        body: BodyRef,
        _: Generation,
        client: ClientId,
    ) -> Stored<'_, Option<UserId>> {
        Box::pin(self.read(body, move |page| page.owners.get(&client).copied()))
    }

    fn log_view(&self, body: BodyRef, point: BodyPoint) -> Stored<'_, Option<LogView>> {
        let seq = Position::from(point).seq.get();
        Box::pin(self.read(body, move |page| {
            let last = page.last().seq;
            (!page.is_gone).then(|| LogView {
                generation: page.generation,
                last,
                snapshot: page.snapshot_at,
                entry: page.rows.get(&seq).map(|row| row.writer),
                rest_is_there: (seq + 1..=last.get()).all(|seq| page.rows.contains_key(&seq)),
            })
        }))
    }

    fn log_after(&self, body: BodyRef, _: Generation, after: LogSeq) -> Stored<'_, LogPage> {
        let look = move |page: &mut Page| {
            let next = after.get() + 1;
            if page.cleaned_after.is_some_and(|last| after.get() >= last) {
                return LogPage::Hole;
            }
            if page.last().seq <= after {
                return LogPage::End;
            }
            let mut bytes = 0;
            let rows = page.rows.range(next..).take(1_000).take_while(|(_, row)| {
                let is_first = bytes == 0;
                bytes += row.data.len();
                is_first || bytes <= 1 << 20
            });
            let rows: Vec<_> = rows.collect();
            match (rows.first(), rows.last()) {
                (Some((first, _)), Some((last, row))) if **first == next => LogPage::Entries {
                    last: LogEntry {
                        seq: LogSeq::new(**last),
                        writer: row.writer,
                    },
                    updates: rows
                        .iter()
                        .map(|(_, row)| StoredUpdate::from_log(row.data.clone()))
                        .collect(),
                },
                (Some(_) | None, _) => LogPage::Hole,
            }
        };
        Box::pin(async move {
            let found = self.read(body, look).await;
            let lag = *self.log_lag.lock().unwrap();
            tokio::time::sleep(lag).await;
            found
        })
    }

    fn save_bodies(&self, batches: Vec<Arc<Batch>>) -> Stored<'_, Vec<BatchOutcome>, SaveError> {
        Box::pin(self.save(batches))
    }

    fn store_projection(&self, body: BodyRef, projection: Projection) -> Stored<'_, bool> {
        Box::pin(self.read(body, move |page| {
            page.projections.push(projection);
            true
        }))
    }

    fn store_snapshot(&self, body: BodyRef, new: NewSnapshot) -> Stored<'_, bool> {
        Box::pin(self.read(body, move |page| {
            let is_current =
                page.generation == new.generation && page.snapshot_at.seq == new.replaces;
            if is_current {
                page.snapshot = Some(new.snapshot.into_bytes().into());
                page.snapshot_at = new.through;
            }
            is_current
        }))
    }

    fn capture_revision(&self, body: BodyRef, revision: NewRevision) -> Stored<'_, ()> {
        Box::pin(self.read(body, move |page| page.revisions.push(revision)))
    }

    fn mark_damaged(&self, body: BodyRef, damaged: DamagedBody) -> Stored<'_, bool> {
        Box::pin(self.read(body, move |page| {
            let is_current = page.generation == damaged.generation;
            if is_current {
                page.damage = Some(damaged);
            }
            is_current
        }))
    }

    fn start_over(
        &self,
        body: BodyRef,
        restart: Restart,
        new: NewBody,
    ) -> Stored<'_, Option<Position>> {
        let store = move |page: &mut Page| {
            let from = Position::new(page.generation, page.last());
            if restart.from != from {
                return None;
            }
            let start = LogEntry {
                seq: LogSeq::START,
                writer: self.epoch,
            };
            *page = Page {
                generation: Generation::new(page.generation.get() + 1),
                snapshot: Some(new.snapshot.into_bytes().into()),
                snapshot_at: start,
                revisions: std::mem::take(&mut page.revisions),
                ..Page::new()
            };
            Some(Position::new(page.generation, start))
        };
        Box::pin(async move {
            let begun = self.read(body, store).await?;
            if self.loses_restarts.load(Ordering::Relaxed) {
                return Err(DbError::OutcomeUnknown(anyhow!("no answer")));
            }
            Ok(begun)
        })
    }

    fn recover_body<'a>(
        &'a self,
        _scope: &'a Scope,
        _page: PageId,
        _recovery: Recovery,
        _new: NewBody,
    ) -> Stored<'a, Option<Position>> {
        Box::pin(async { Err(DbError::Internal(anyhow!("nobody recovers a page here"))) })
    }

    fn bodies_behind(&self, after: Option<PageId>, limit: u32) -> Stored<'_, Vec<Behind>> {
        Box::pin(async move {
            self.reachable()?;
            let inner = self.lock();
            let behind = inner.behind.iter().copied();
            let behind =
                behind.filter(|page| after.is_none_or(|after| page.body.page_id() > after));
            Ok(behind.take(usize::try_from(limit).unwrap()).collect())
        })
    }

    fn clean_log(&self) -> Stored<'_, u64> {
        Box::pin(async move {
            self.reachable()?;
            let mut inner = self.lock();
            inner.cleaned += 1;
            Ok(0)
        })
    }
}
