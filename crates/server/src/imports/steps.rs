//! The steps of an import, one for each turn that it has: some notes are listed, some are read, some become pages, or
//! some of these get their links.

use std::ops::Range;
use std::time::{Duration, Instant};

use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use zettel_api::{ImportProblem, ItemOrdinal};
use zettel_db::imports::{ImportArchive, ImportJob, ImportStage, NewItem, Progress};
use zettel_db::{DbError, in_time};
use zettel_import::Export;

use super::archive::{holds_too_much, limits};
use super::care::Careful;
use super::files::store_files;
use super::listing::List;
use super::pages::{self, MakeError, draft_some, imported};
use super::reader::ArchiveReader;
use super::reading::{self, read_some};
use super::run::{Halt, Worker, check};
use super::session::{Kept, Places, Session, Wishes};
use super::whole::{Bounds, NoPages};
use crate::cpu::CpuPanic;

const MIB: usize = 1 << 20;

/// The memory for work that is enough for most steps.
const USUAL_WORK: usize = 12 * MIB;

/// How many notes are listed in one step, and how much what the export says of them takes together. The list is read
/// again for each step, so these are as many as go well into memory.
const LISTED: usize = 10_000;
const MOST_RAW: usize = 8 * MIB;

/// What is stored of the list with one statement.
const STORED_AT_ONCE: usize = 500;
const RAW_AT_ONCE: usize = MIB;

/// After so many new pages Postgres has to know that there are more than before.
const MANY: usize = 1_000;

/// How often links are stored in one step.
const LINKED: usize = 10;

/// What is known about an import from the steps before.
#[derive(Debug)]
pub(super) struct Memo {
    /// How much memory the export takes when it is open.
    held: usize,
    /// How much its next step takes beside that.
    work: usize,
    /// Opening it takes all the memory that there is, which is more than going on with it does.
    opens_with_all: bool,
    careful: Careful,
    /// How many pages there are of it.
    made: usize,
    /// How long it took to open its export the last time.
    pub(super) opening: Duration,
    /// And the longest step in its last turn: nothing can end one in the middle.
    pub(super) longest_step: Duration,
    /// The last note that has its links, and the number of reasons there were for it.
    linked: Option<(i32, ItemOrdinal)>,
}

impl Default for Memo {
    /// Enough for a few thousand notes that are not very long.
    fn default() -> Self {
        Self {
            held: 12 * MIB,
            work: USUAL_WORK,
            opens_with_all: false,
            careful: Careful::default(),
            made: 0,
            opening: Duration::ZERO,
            longest_step: Duration::ZERO,
            linked: None,
        }
    }
}

/// How many times as long as opening its export the turn of an import is, so that little is lost by opening it anew.
const WORTH_OPENING: u32 = 10;

impl Memo {
    /// How long its turn has to be.
    pub(super) fn turn(&self) -> Duration {
        let worth = self.opening.saturating_mul(WORTH_OPENING);
        worth.max(self.longest_step)
    }

    /// For tests, as if there were so many pages already.
    #[cfg(test)]
    pub(super) fn count_from(&mut self, made: usize) {
        self.made = made;
    }

    /// For tests, as if it were an export that only just fits.
    #[cfg(test)]
    pub(super) fn open_with_all(&mut self) {
        self.opens_with_all = true;
    }

    /// For tests, to have a step take so much.
    #[cfg(test)]
    pub(super) fn ask_for(&mut self, bytes: usize) {
        self.work = bytes;
    }

    /// Only one step had to have more. If all after it asked for as much, they would hardly ever get it beside others.
    fn shrink(&mut self, kept: &mut Kept) {
        self.work = USUAL_WORK;
        kept.share_bytes = kept.session.held_bytes().saturating_add(self.work);
    }

    /// The next step gets more to work with.
    fn grow(&mut self) -> Halt {
        self.work = self.work.saturating_mul(2);
        Halt::MoreMemory
    }
}

/// How the step after this one goes on.
fn go_on(progress: Progress) -> Result<(), Halt> {
    match progress {
        Progress::Stored => Ok(()),
        Progress::Over => Err(Halt::Over),
    }
}

impl Worker {
    /// Does one step. Returns what is open, if the next one can use it.
    pub(super) async fn step(
        &self,
        job: &ImportJob,
        kept: Option<Kept>,
        (memo, end): (&mut Memo, &CancellationToken),
    ) -> Result<Option<Kept>, Halt> {
        let kept = match kept {
            Some(kept) => Some(self.take_up(kept).await?),
            None => None,
        };
        let mut kept = match &job.stage {
            ImportStage::Listing { archive, listed } => {
                let kept = self.opened(job, archive, kept, (memo, end)).await?;
                self.list(
                    job,
                    kept,
                    (memo, usize::try_from(*listed).unwrap_or(usize::MAX)),
                )
                .await?
            }
            ImportStage::Reading { archive } => {
                let kept = self.opened(job, archive, kept, (memo, end)).await?;
                self.read(job, kept, memo).await?
            }
            ImportStage::Running {
                archive,
                root,
                choices,
            } => {
                let is_new = kept.is_none();
                let kept = self.opened(job, archive, kept, (memo, end)).await?;
                if is_new {
                    in_time(self.db.drop_import_leftovers(job)).await?;
                }
                let wishes = Wishes::new(*root, choices);
                self.make(job, kept, (memo, wishes)).await?
            }
            ImportStage::Linking { reasons } => {
                if self.link(job, *reasons, memo).await? {
                    let _progress = in_time(self.db.leave_it_at_that(job)).await?;
                    memo.linked = None;
                }
                None
            }
            ImportStage::Clearing => {
                let _progress = in_time(self.db.clear_import_record(job)).await?;
                None
            }
        };
        // Others may need it before the next step.
        if let Some(kept) = &mut kept {
            kept.share = None;
        }
        Ok(kept)
    }

    /// Goes on with what is open, if its memory is still there.
    async fn take_up(&self, mut kept: Kept) -> Result<Kept, Halt> {
        let share = self.purse.again(kept.workspace, kept.share_bytes).await;
        let share = share.ok_or(Halt::NoMemory)?;
        kept.session.give(&share);
        kept.share = Some(share);
        Ok(kept)
    }

    async fn opened(
        &self,
        job: &ImportJob,
        archive: &ImportArchive,
        kept: Option<Kept>,
        (memo, end): (&mut Memo, &CancellationToken),
    ) -> Result<Kept, Halt> {
        match kept {
            Some(kept) => Ok(kept),
            None => self.open(job, archive, (memo, end)).await,
        }
    }

    /// Opens the export, with as much memory as that takes.
    async fn open(
        &self,
        job: &ImportJob,
        archive: &ImportArchive,
        (memo, end): (&mut Memo, &CancellationToken),
    ) -> Result<Kept, Halt> {
        let most_held = self.purse.most_held();
        memo.held = memo.held.min(most_held);
        loop {
            let bytes = match memo.opens_with_all {
                true => usize::MAX,
                false => memo.held.saturating_add(memo.work),
            };
            let share = self.purse.share(job.workspace_id(), bytes).await;
            let share = share.ok_or(Halt::NoMemory)?;
            let size = archive.bytes;
            let (reader, trouble) = ArchiveReader::new(archive.blob.clone(), size, end.clone());
            // While it is opened there are more names than after that, and nothing is worked on yet.
            let (all, is_all) = (share.bytes, share.is_all);
            let begun = Instant::now();
            let held = if is_all { all } else { memo.held };
            let limits = limits(archive.max_file_bytes, held);
            let opened = self.compute(share, move |_share| Export::open(reader, &limits));
            let (share, opened) = self.in_time(opened).await?;
            check(&trouble)?;
            let mut export = match opened {
                Err(error) if holds_too_much(&error) && !is_all => {
                    memo.opens_with_all = memo.held >= most_held;
                    memo.held = memo.held.saturating_mul(3).min(most_held);
                    continue;
                }
                opened => opened?,
            };
            let places = match &job.stage {
                ImportStage::Reading { .. } | ImportStage::Running { .. } => {
                    self.places(job, &mut export).await?
                }
                ImportStage::Listing { .. }
                | ImportStage::Linking { .. }
                | ImportStage::Clearing => Places::default(),
            };
            let mut session = Session {
                export,
                places,
                max_file_bytes: archive.max_file_bytes,
                room: 0,
                is_all: false,
                most_of_page: self.purse.most_of_page(),
            };
            let held = session.held_bytes();
            if held > most_held {
                return Err(Halt::Problem(ImportProblem::TooLarge));
            }
            session.give(&share);
            memo.opening = begun.elapsed();
            return Ok(Kept {
                workspace: job.workspace_id(),
                import: job.import_id(),
                session,
                trouble,
                end: end.clone(),
                share_bytes: share.bytes.min(held.saturating_add(memo.work)),
                share: Some(share),
            });
        }
    }

    /// Where the notes of the export go, and those of earlier ones are.
    async fn places(
        &self,
        job: &ImportJob,
        export: &mut Export<ArchiveReader>,
    ) -> Result<Places, Halt> {
        let stored = in_time(self.db.import_places(job)).await?;
        let earlier = in_time(self.db.earlier_pages(job)).await?;
        let places = Places::new(export.tree(), stored, earlier).map_err(Halt::Bug)?;
        export.know(places.earlier());
        Ok(places)
    }

    /// What nothing can have an analysis wait for: the import ends as one that is too large.
    async fn in_time<T>(&self, work: impl Future<Output = Result<T, CpuPanic>>) -> Result<T, Halt> {
        match timeout(self.longest_step, work).await {
            Ok(done) => Ok(done?),
            Err(_elapsed) => Err(Halt::Problem(ImportProblem::TooLarge)),
        }
    }

    /// Lists the notes after the first `listed`.
    async fn list(
        &self,
        job: &ImportJob,
        kept: Kept,
        (memo, listed): (&mut Memo, usize),
    ) -> Result<Option<Kept>, Halt> {
        if listed == 0 && List::new(&kept.session.export).is_in_wrong_format() {
            return Err(Halt::Problem(ImportProblem::WrongFormat));
        }
        let (range, raw_bytes) = next_to_list(&kept.session, listed);
        // It is there as text, in the statement, and once more on its way to the database.
        if raw_bytes.saturating_mul(4) > kept.session.room && !kept.session.is_all {
            return Err(memo.grow());
        }
        let is_last = range.end == List::new(&kept.session.export).count();
        let notes = kept.session.export.tree().notes().len();
        let of_notes = range.start.min(notes)..range.end.min(notes);
        let work = self.compute(kept, move |kept| {
            let raw = kept.session.export.raw_notes(of_notes)?;
            let list = List::new(&kept.session.export);
            Ok::<_, Halt>(list.items(range, raw))
        });
        let (kept, items) = self.in_time(work).await?;
        check(&kept.trouble)?;
        let mut items = items?;
        while !items.is_empty() {
            let rest = items.split_off(stored_at_once(&items));
            let storing = in_time(self.db.store_import_items(job, &items));
            go_on(storing.await?)?;
            items = rest;
        }
        if !is_last {
            return Ok(Some(kept));
        }
        let work = self.compute(kept, |kept| List::new(&kept.session.export).report());
        let (_kept, report) = self.in_time(work).await?;
        let finishing = in_time(self.db.finish_listing(job, &report));
        go_on(finishing.await?)?;
        memo.work = USUAL_WORK;
        Ok(None)
    }

    /// Reads the next notes, and completes the report if there are none.
    async fn read(
        &self,
        job: &ImportJob,
        kept: Kept,
        memo: &mut Memo,
    ) -> Result<Option<Kept>, Halt> {
        let unread = in_time(self.db.unread_notes(job, reading::MOST_NOTES));
        let unread = unread.await?;
        if unread.is_empty() {
            drop(kept);
            go_on(self.db.finish_analysis(job).await?)?;
            return Ok(None);
        }
        let work = self.compute(kept, move |kept| {
            let end = kept.end.clone();
            let bounds = Bounds {
                room: kept.session.room,
                is_over: &|| end.is_cancelled(),
            };
            read_some(&mut kept.session, &unread, bounds)
        });
        let (mut kept, read) = self.in_time(work).await?;
        check(&kept.trouble)?;
        if kept.end.is_cancelled() {
            // It may have left something out because of that.
            return Err(Halt::Stopping);
        }
        let read = match read {
            Err(NoPages::NoRoom) => return Err(memo.grow()),
            Err(NoPages::Export(error)) => return Err(error.into()),
            Err(error @ NoPages::Unfit) => return Err(Halt::Bug(error.into())),
            Ok(read) => read,
        };
        let storing = in_time(self.db.store_read_notes(job, &read));
        go_on(storing.await?)?;
        memo.shrink(&mut kept);
        Ok(Some(kept))
    }

    /// Makes the pages of the next notes. Without any, the pages that are there get the rest of their links, and the
    /// import ends.
    async fn make(
        &self,
        job: &ImportJob,
        kept: Kept,
        (memo, wishes): (&mut Memo, Wishes),
    ) -> Result<Option<Kept>, Halt> {
        let pending = in_time(self.db.pending_notes(job, pages::MOST_NOTES));
        let pending = pending.await?;
        if pending.is_empty() {
            drop(kept);
            if self.link(job, 0, memo).await? {
                go_on(self.db.finish_import(job).await?)?;
            }
            return Ok(None);
        }
        let begun = Instant::now();
        let care = memo.careful.care();
        let drafted = self.compute(kept, move |kept| {
            let end = kept.end.clone();
            let bounds = Bounds {
                room: kept.session.room,
                is_over: &|| end.is_cancelled(),
            };
            draft_some(&mut kept.session, &wishes, &pending, (care, bounds))
        });
        let (kept, drafted) = drafted.await?;
        check(&kept.trouble)?;
        if kept.end.is_cancelled() {
            return Err(Halt::Stopping);
        }
        let drafted = match drafted {
            Err(MakeError::NoRoom) => return Err(memo.grow()),
            drafted => drafted?,
        };
        let count = drafted.len();
        let trouble = kept.trouble.clone();
        let stored = store_files(self, job, kept, &drafted).await;
        // Before what was made of it: that would say that the archive is at fault.
        check(&trouble)?;
        let (kept, arrivals) = stored?;
        let (mut kept, pages) = self
            .compute(kept, move |_kept| imported(drafted, arrivals))
            .await?;
        let pages = pages.map_err(Halt::Bug)?;
        let made = self.db.commit_import_pages(&self.writer, job, &pages);
        match made.await {
            Ok(progress) => {
                go_on(progress)?;
                memo.careful.done(count);
                let before = memo.made;
                memo.made += count;
                if before < MANY && memo.made >= MANY {
                    in_time(self.db.count_new_pages()).await?;
                }
                let id = job.import_id().0;
                tracing::debug!(import = %id, count, took = ?begun.elapsed(), "an import has got on");
            }
            Err(error) => memo.careful.after(error, count)?,
        }
        memo.shrink(&mut kept);
        Ok(Some(kept))
    }

    /// Stores some of the links that pages still lack. Returns whether that were the last. `reasons` is how many reasons
    /// there were to look at them: if there is another one, it begins anew.
    async fn link(&self, job: &ImportJob, reasons: i32, memo: &mut Memo) -> Result<bool, DbError> {
        let mut last = memo.linked.filter(|(before, _)| *before == reasons);
        for _ in 0..LINKED {
            let after = last.map(|(_, note)| note);
            let next = in_time(self.db.link_import_pages(job, after)).await?;
            last = next.map(|note| (reasons, note));
            memo.linked = last;
            if last.is_none() {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// The next notes to list, and how long what the export says of them is.
fn next_to_list<R>(session: &Session<R>, listed: usize) -> (Range<usize>, usize) {
    let all = List::new(&session.export).count();
    let notes = session
        .export
        .tree()
        .notes()
        .get(listed..)
        .unwrap_or_default();
    let mut end = listed;
    let mut raw_bytes = 0;
    for note in notes.iter().take(LISTED) {
        let length = usize::try_from(note.raw_bytes).unwrap_or(usize::MAX);
        if end > listed && raw_bytes + length > MOST_RAW {
            return (listed..end, raw_bytes);
        }
        end += 1;
        raw_bytes += length;
    }
    // Those that are no notes in the tree have nothing of the kind.
    if end >= session.export.tree().notes().len() {
        end = all.min(listed + LISTED).max(end);
    }
    (listed..end, raw_bytes)
}

/// How many of these items go with the first statement: at least one.
fn stored_at_once(items: &[NewItem]) -> usize {
    let mut bytes = 0;
    let lengths = items
        .iter()
        .map(|item| item.raw.as_ref().map_or(0, String::len));
    let fitting = lengths.take(STORED_AT_ONCE).take_while(|length| {
        bytes += length;
        bytes <= RAW_AT_ONCE
    });
    fitting.count().max(1)
}
