//! An export on its way to whoever asked for it, which can take hours.
//!
//! Nothing is read before it can be sent: the next page is asked for when the bytes of the one before are taken.
//! So an export holds one page, or one piece of a file, however much there is, and a reader who is slow makes
//! the server wait and not keep. It holds no connection to the database between two questions.

use std::collections::VecDeque;
use std::time::Duration;

use axum::body::Body;
use bytes::Bytes;
use futures_util::stream::{self, BoxStream, StreamExt as _};
use tokio::time::Instant;
use zettel_api::{ApiErrorCode, ExportEnd, WorkspaceRole};
use zettel_db::files::ByteRange;
use zettel_db::{DbError, PageAccess, PagePlace, Refusal, Scope};
use zettel_export::{Archive, Closing, FilePlace, Place};

use super::last::Record;
use super::page::{self, Read};
use super::room::{Kept, Turn};
use super::threads::{Threads, Whole};
use crate::app_error::AppError;
use crate::content::Claim;
use crate::{ApiError, AppState, Lane};

/// How long somebody may go on reading one file, or wait before they take what is ready for them, after
/// their access was taken away. A page is asked about when its turn comes, whatever the time.
const LOOK_AGAIN: Duration = Duration::from_secs(10);

/// How long an export may take. Whoever takes it at the least speed gets about 675 MiB in that time, and the
/// turn is for somebody else after it, whatever is left.
pub(super) const LONGEST: Duration = Duration::from_secs(12 * 60 * 60);

/// What is said in the log of an export that took too long.
pub(super) const TOOK_TOO_LONG: &str = "an export may take twelve hours, and this one took longer";

/// The most that is given out at a time.
const PIECE: usize = 256 << 10;

/// An export that is under way.
pub(super) struct Export {
    state: AppState,
    /// Who reads, as they were when it was looked at the last time.
    scope: Scope,
    /// The role that the plan was made with. Whoever has less by now would get the rest of another
    /// export than theirs, so theirs ends.
    began_as: WorkspaceRole,
    looked: Instant,
    look_again: Duration,
    began: Instant,
    longest: Duration,
    /// Always there, but while the processor has it.
    archive: Option<Archive>,
    kept: Kept,
    step: Step,
    /// The page whose text or files are on their way.
    page: Option<(Place, PageAccess)>,
    /// What is made and not taken yet: of one page, or one piece of a file.
    ready: VecDeque<Bytes>,
    /// The memory for what was made of the page, until the last of it is taken.
    claim: Option<Claim>,
    /// It says what became of this export before the next one of its account has the turn.
    record: Record,
    /// Until all of it was given out, or nobody wants it any more.
    _turn: Turn,
}

enum Step {
    /// The page with this number in the plan is next.
    Pages(usize),
    /// The threads of comments on the page that was written, and then its files.
    Threads(Threads, Files),
    /// The files of the page before that one.
    Files(Files),
    /// What an archive ends with.
    Closing,
    Done,
}

struct Files {
    /// The page that comes after them.
    then: usize,
    waiting: VecDeque<FilePlace>,
    /// The bytes of the one that is being written.
    open: Option<BoxStream<'static, Result<Bytes, DbError>>>,
}

/// An export that ends before its end.
#[derive(Debug)]
struct Early {
    error: AppError,
    /// What its reader is told, where that is known from more than the error.
    why: Option<ExportEnd>,
}

impl From<AppError> for Early {
    fn from(error: AppError) -> Self {
        Self { error, why: None }
    }
}

impl Early {
    fn because(why: ExportEnd) -> impl FnOnce(AppError) -> Self {
        let why = Some(why);
        move |error| Self { error, why }
    }
}

/// What an error says of itself. What is wrong here is for the log of the server, and not for its readers.
fn why_of(code: ApiErrorCode) -> ExportEnd {
    use ApiErrorCode::{Forbidden, NotFound, PageTrashed, Unauthenticated};
    if matches!(code, Unauthenticated | Forbidden | NotFound | PageTrashed) {
        ExportEnd::NotAllowed
    } else {
        ExportEnd::ServerFault
    }
}

/// What the connection of an export that ended early is closed with.
#[derive(Debug, thiserror::Error)]
#[error("the export ended early: {0:?}")]
struct Ended(ApiErrorCode);

impl Export {
    /// For somebody who has a turn, and the memory for the plan in `kept`.
    pub(super) fn new(
        state: &AppState,
        scope: Scope,
        archive: Archive,
        (kept, turn): (Kept, Turn),
    ) -> Self {
        Self {
            record: state.exports().last().begin(&scope),
            state: state.clone(),
            began_as: scope.acting_role(),
            scope,
            looked: Instant::now(),
            look_again: LOOK_AGAIN,
            began: Instant::now(),
            longest: LONGEST,
            archive: Some(archive),
            kept,
            step: Step::Pages(0),
            page: None,
            ready: VecDeque::new(),
            claim: None,
            _turn: turn,
        }
    }

    /// An error ends the connection, so that nobody takes what they have for the whole archive: it is not one
    /// without its last entry.
    pub(super) fn body(self) -> Body {
        Body::from_stream(stream::try_unfold(self, |mut export| async move {
            match export.next().await {
                Ok(Some(piece)) => Ok(Some((piece, export))),
                Ok(None) => {
                    export.record.whole();
                    Ok(None)
                }
                Err(Early { error, why }) => {
                    let said = error.to_string();
                    // Whatever is wrong with the server is in the log by this.
                    let code = ApiError::from(error).code();
                    export.record.broke_off(why.unwrap_or_else(|| why_of(code)));
                    tracing::warn!(?code, why = said, "an export ended early");
                    Err(Ended(code))
                }
            }
        }))
    }

    async fn next(&mut self) -> Result<Option<Bytes>, Early> {
        loop {
            // First: a reader who paused gets nothing that was made for them before.
            self.look_again().await?;
            if let Some(piece) = self.ready.pop_front() {
                return Ok(Some(piece));
            }
            self.claim = None;
            match self.step {
                Step::Pages(number) => self.page(number).await?,
                Step::Threads(..) => self.thread().await?,
                Step::Files(_) => self.file().await?,
                Step::Closing => self.close().await?,
                Step::Done => return Ok(None),
            }
            let held = self.gather()?;
            let kept = self.kept.grow_to(held).await;
            kept.map_err(Early::because(ExportEnd::NotEnoughMemory))?;
        }
    }

    /// Fails if the server stops or the export has taken too long, and now and then asks who reads, as
    /// [`Export::look`] does.
    async fn look_again(&mut self) -> Result<(), Early> {
        if self.state.shutdown().is_cancelled() {
            let message = "the server is stopping";
            let error = AppError::refused(ApiErrorCode::Unavailable, message);
            return Err(Early::because(ExportEnd::ServerStopped)(error));
        }
        if self.began.elapsed() >= self.longest {
            let error = AppError::refused(ApiErrorCode::RateLimited, TOOK_TOO_LONG);
            return Err(Early::because(ExportEnd::TookTooLong)(error));
        }
        if self.looked.elapsed() < self.look_again {
            return Ok(());
        }
        Ok(self.look().await?)
    }

    /// Fails if what they came in with is not good any more, if they are no member any more or less of one,
    /// or may not read the page any more that they are getting.
    async fn look(&mut self) -> Result<(), AppError> {
        let db = self.state.db();
        let now = match &mut self.page {
            None => db.enter_again(&self.scope).await?,
            Some((_, page)) => {
                let (now, again) = db.enter_again_at(&self.scope, page.page_id()).await?;
                *page = again
                    .filter(|page| page.place() == PagePlace::Live)
                    .ok_or(Refusal::NO_PAGE)?;
                now
            }
        };
        self.is_now(now)
    }

    /// Takes the reader as they are now.
    ///
    /// # Errors
    ///
    /// [`Refusal::ROLE_TOO_LOW`] for somebody whose role is less than the one that the plan was made with: a
    /// guest gets no rest of a member's export, not even the list of what is left out of it.
    fn is_now(&mut self, now: Scope) -> Result<(), AppError> {
        if now.acting_role() < self.began_as {
            return Err(Refusal::ROLE_TOO_LOW.into());
        }
        self.scope = now;
        self.looked = Instant::now();
        Ok(())
    }

    fn archive(&mut self) -> Result<&mut Archive, AppError> {
        self.archive.as_mut().ok_or_else(lost)
    }

    /// Does `work` on the archive where it holds up nobody who opens a page.
    async fn on_processor<T: Send + 'static>(
        &mut self,
        work: impl FnOnce(&mut Archive) -> T + Send + 'static,
    ) -> Result<T, AppError> {
        let mut archive = self.archive.take().ok_or_else(lost)?;
        let work = move || {
            let done = work(&mut archive);
            (archive, done)
        };
        let (archive, done) = self.state.cpu().run(Lane::Bulk, work).await?;
        self.archive = Some(archive);
        Ok(done)
    }

    /// Reads the page at `number` and writes it, or says that it is gone.
    async fn page(&mut self, number: usize) -> Result<(), AppError> {
        self.page = None;
        let Some((place, id)) = self.archive()?.plan().at(number) else {
            // What an archive ends with names every page of the plan, so it is for who is let in still.
            self.look().await?;
            self.step = Step::Closing;
            return Ok(());
        };
        self.step = Step::Pages(number + 1);
        let (now, read) = page::read(&self.state, &self.scope, id).await?;
        self.is_now(now)?;
        let Some(read) = read else {
            self.archive()?.gone(place);
            return Ok(());
        };
        let Read {
            access,
            data,
            claim,
            threads,
        } = read;
        self.claim = claim;
        self.page = Some((place, access));
        let written = self.on_processor(move |archive| archive.page(place, data));
        let files = written.await?.map_err(fault)?;
        self.state.read_counts().add_exported(&self.scope);
        let files = Files {
            then: number + 1,
            waiting: files.into(),
            open: None,
        };
        match threads {
            Some(threads) => self.step = Step::Threads(threads, files),
            None if files.waiting.is_empty() => {}
            None => self.step = Step::Files(files),
        }
        Ok(())
    }

    /// Reads the next thread of the page and writes it, or ends the file that has them.
    async fn thread(&mut self) -> Result<(), AppError> {
        let (Step::Threads(threads, _), Some((_, page))) = (&mut self.step, &self.page) else {
            return Err(lost());
        };
        let next = threads.next(self.state.db(), page).await?;
        let Some(Whole { thread, people }) = next else {
            self.archive()?.threads_end().map_err(fault)?;
            let Step::Threads(_, files) = std::mem::replace(&mut self.step, Step::Closing) else {
                return Err(lost());
            };
            self.step = Step::Files(files);
            return Ok(());
        };
        let written = self.on_processor(move |archive| {
            archive.name(people);
            archive.thread(&thread)
        });
        written.await?.map_err(fault)
    }

    /// Writes the next piece of a file, or begins the next file.
    async fn file(&mut self) -> Result<(), AppError> {
        let (Step::Files(files), Some((place, page))) = (&mut self.step, &self.page) else {
            return Err(lost());
        };
        let archive = self.archive.as_mut().ok_or_else(lost)?;
        if let Some(bytes) = &mut files.open {
            match bytes.next().await.transpose()? {
                Some(piece) => archive.file_piece(&piece).map_err(fault)?,
                None => {
                    archive.file_end().map_err(fault)?;
                    files.open = None;
                }
            }
            return Ok(());
        }
        let Some(file) = files.waiting.pop_front() else {
            self.step = Step::Pages(files.then);
            return Ok(());
        };
        match self.state.db().file_on_page(page, file.file.id).await {
            Ok(stored) if stored.size == u64::from(file.file.size_bytes) => {
                archive.file_start(&file).map_err(fault)?;
                let all = ByteRange {
                    start: 0,
                    end: stored.size,
                };
                files.open = Some(stored.blob.store().read(&stored.blob, all));
            }
            // It was taken off the page since, or its bytes are others now than the page's file for Zettel says.
            Ok(_) | Err(DbError::Refused(Refusal::NO_FILE)) => archive.file_lost(*place, &file),
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }

    async fn close(&mut self) -> Result<(), AppError> {
        self.page = None;
        match self.on_processor(Archive::close).await?.map_err(fault)? {
            Closing::More => {}
            Closing::Done => self.step = Step::Done,
        }
        Ok(())
    }

    /// Takes what the archive has made, in pieces, and says how much it keeps.
    fn gather(&mut self) -> Result<usize, AppError> {
        let archive = self.archive.as_mut().ok_or_else(lost)?;
        loop {
            let mut made = Bytes::from(archive.take());
            if made.is_empty() {
                break;
            }
            while made.len() > PIECE {
                self.ready.push_back(made.split_to(PIECE));
            }
            self.ready.push_back(made);
        }
        // The directory grows with every file as well, which the plan knew nothing of.
        Ok(archive.held())
    }
}

fn lost() -> AppError {
    AppError::Internal(anyhow::anyhow!("an export has lost its archive"))
}

fn fault(error: zettel_export::ArchiveError) -> AppError {
    AppError::Internal(error.into())
}

#[cfg(test)]
#[path = "stream_tests.rs"]
mod tests;
