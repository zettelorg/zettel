//! The bodies of pages in memory, with every way in which a database can fail.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use anyhow::anyhow;
use tokio::sync::watch;
use tokio::time::Instant;
use uuid::Uuid;
use zettel_api::{BodyPoint, PageId, UserId, VersionId};
use zettel_collab::{
    Batch, BatchOutcome, Generation, LogEntry, LogSeq, LogView, OpenBody, Position, SettledSoFar,
    StoredUpdate, WriterEpoch,
};
use zettel_db::body::{
    Behind, BodyRef, DamagedBody, Kept, LogPage, NewBody, NewRevision, NewSnapshot, Opened,
    Projection, ReadBody, Recovery, Restart, SaveError,
};
use zettel_db::{DbError, Scope};
use zettel_doc::engine::ClientId;
use zettel_test_support::passes;

use super::page::Page;
use crate::collab::{BodyStore, Stored, VersionTurn};

/// What becomes of one save.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::collab) enum Fate {
    Stored,
    /// The same, after so much time on the clock of the test, which the test has stopped.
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

/// What becomes of the answer when a page gets a new document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Restarts {
    #[default]
    Told,
    /// It is stored, and the answer is lost.
    Lost,
    /// The answer is lost, and it is not stored yet.
    Held,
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
    thinned: u64,
    /// Pages whose new document was sent to be committed, and is not there yet.
    landing: BTreeMap<PageId, NewBody>,
}

/// Clones share the pages.
#[derive(Clone)]
pub(in crate::collab) struct FakeStore {
    epoch: WriterEpoch,
    inner: Arc<Mutex<Inner>>,
    /// While it is away, everything fails.
    is_away: Arc<watch::Sender<bool>>,
    /// What becomes of the answer when a page gets a new document.
    restarts: Arc<Mutex<Restarts>>,
    /// Whether what takes the place of a log is not stored.
    keeps_logs: Arc<AtomicBool>,
    reads: Passage,
    logs: Passage,
    takes: Arc<Mutex<Duration>>,
    /// Whether saves that are held may go on.
    goes_on: Arc<watch::Sender<bool>>,
}

/// Where in the store a test can hold back whoever comes, and count them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::collab) enum At {
    /// Before anything is read. Who is counted here reads at the moment, and has a connection for it.
    Reads,
    /// After a part of the log was read, before it arrives. Who is counted here has it on its way.
    Logs,
}

/// Whether those who come get through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::collab) enum Door {
    Open,
    Shut,
}

/// One such place. Clones share it.
#[derive(Clone)]
struct Passage {
    door: Arc<watch::Sender<Door>>,
    there: Arc<AtomicUsize>,
}

impl Passage {
    fn new() -> Self {
        Self {
            door: Arc::new(watch::Sender::new(Door::Open)),
            there: Arc::default(),
        }
    }

    /// Waits while the door is shut. The caller is counted from now until it drops what it gets.
    async fn pass(&self) -> Counted<'_> {
        let counted = Counted::among(&self.there);
        // An error would mean that the store is gone.
        let _ = self
            .door
            .subscribe()
            .wait_for(|door| *door == Door::Open)
            .await;
        counted
    }
}

/// Counts one more, until this is dropped.
struct Counted<'a>(&'a AtomicUsize);

impl<'a> Counted<'a> {
    fn among(count: &'a AtomicUsize) -> Self {
        count.fetch_add(1, Ordering::Relaxed);
        Self(count)
    }
}

impl Drop for Counted<'_> {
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
                thinned: 0,
                landing: BTreeMap::new(),
            })),
            is_away: Arc::new(watch::Sender::new(false)),
            restarts: Arc::default(),
            keeps_logs: Arc::default(),
            reads: Passage::new(),
            logs: Passage::new(),
            takes: Arc::default(),
            goes_on: Arc::new(watch::Sender::new(false)),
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
        *self.restarts.lock().unwrap() = Restarts::Lost;
    }

    /// The answer is lost as well, and the new document is there only after [`FakeStore::land`]. Until then the page
    /// is locked, and everybody who looks at it finds the old one.
    pub(in crate::collab) fn hold_restarts(&self) {
        *self.restarts.lock().unwrap() = Restarts::Held;
    }

    pub(in crate::collab) fn is_landing(&self, page: PageId) -> bool {
        self.lock().landing.contains_key(&page)
    }

    /// Stores the new documents that were held.
    pub(in crate::collab) fn land(&self) {
        let landing = std::mem::take(&mut self.lock().landing);
        for (page, new) in landing {
            self.page(page, |page| page.start_over(new, self.epoch));
        }
    }

    pub(in crate::collab) fn keep_logs(&self) {
        self.keeps_logs.store(true, Ordering::Relaxed);
    }

    fn passage(&self, at: At) -> &Passage {
        match at {
            At::Reads => &self.reads,
            At::Logs => &self.logs,
        }
    }

    /// Whoever comes there from now on waits while the door is shut, and so does whoever waits there already.
    pub(in crate::collab) fn door(&self, at: At, door: Door) {
        self.passage(at).door.send_replace(door);
    }

    /// How many are there at the moment, held or not.
    pub(in crate::collab) fn there(&self, at: At) -> usize {
        self.passage(at).there.load(Ordering::Relaxed)
    }

    /// Everything but saving takes so long from now on, on the clock of the test, which the test has stopped.
    pub(in crate::collab) fn slow_down(&self, takes: Duration) {
        *self.takes.lock().unwrap() = takes;
    }

    /// Everything that was held is stored now.
    pub(in crate::collab) fn let_go(&self) {
        self.goes_on.send_replace(true);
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

    /// How often somebody has asked for old versions to be thinned out.
    pub(in crate::collab) fn thinned(&self) -> u64 {
        self.lock().thinned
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
        let _reading = self.reads.pass().await;
        let takes = *self.takes.lock().unwrap();
        if !takes.is_zero() {
            passes(takes).await;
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
                passes(time).await;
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
        let open = move |page: &mut Page| {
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
        };
        Box::pin(async move {
            if self.is_landing(body.page_id()) {
                return Err(DbError::Unavailable(anyhow!("the page is locked")));
            }
            self.read(body, open).await
        })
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
            let _on_its_way = self.logs.pass().await;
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
        let keeps_log = self.keeps_logs.load(Ordering::Relaxed);
        Box::pin(self.read(body, move |page| {
            let is_current = !keeps_log
                && page.generation == new.generation
                && page.snapshot_at.seq == new.replaces;
            if is_current {
                page.snapshot = Some(new.snapshot.into_bytes().into());
                page.snapshot_at = new.through;
            }
            is_current
        }))
    }

    fn capture_revision<'a>(
        &'a self,
        turn: &'a VersionTurn,
        revision: NewRevision,
    ) -> Stored<'a, Option<Kept>> {
        Box::pin(self.read(turn.body(), move |page| {
            let cause = revision.cause;
            page.revisions.push(revision);
            Some(Kept {
                version: VersionId::generate(),
                cause,
                was: None,
            })
        }))
    }

    fn forget_revision<'a>(&'a self, turn: &'a VersionTurn, _kept: Kept) -> Stored<'a, ()> {
        Box::pin(self.read(turn.body(), |page| drop(page.revisions.pop())))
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
        let held = new.clone();
        let store = move |page: &mut Page| {
            let from = Position::new(page.generation, page.last());
            if restart.from != from {
                return None;
            }
            Some(page.start_over(new, self.epoch))
        };
        let restarts = *self.restarts.lock().unwrap();
        let lost = || DbError::OutcomeUnknown(anyhow!("no answer"));
        Box::pin(async move {
            match restarts {
                Restarts::Told => self.read(body, store).await,
                Restarts::Lost => {
                    self.read(body, store).await?;
                    Err(lost())
                }
                Restarts::Held => {
                    self.reachable()?;
                    self.page(body.page_id(), |page| page.is_locked = true);
                    self.lock().landing.insert(body.page_id(), held);
                    Err(lost())
                }
            }
        })
    }

    fn recover_body<'a>(
        &'a self,
        _scope: &'a Scope,
        _turn: &'a VersionTurn,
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

    fn thin_versions(&self) -> Stored<'_, usize> {
        Box::pin(async move {
            self.reachable()?;
            let mut inner = self.lock();
            inner.thinned += 1;
            Ok(0)
        })
    }
}
