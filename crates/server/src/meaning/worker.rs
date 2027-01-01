//! Reads one page after the other.
//!
//! Only pieces that say something new are computed, one at a time, each in a turn of its own on the processor
//! ([`Lane::Meaning`]): so a question of somebody goes before the next piece.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant as Clock};

use tokio::time::{Instant, sleep, sleep_until};
use zettel_api::{PageId, WorkspaceId};
use zettel_db::meaning::{NewMeaning, PageToRead};
use zettel_db::{Db, DbError, in_time};
use zettel_embed::{Embed, NoVector, Read};
use zettel_meaning::{
    CutPage, CutPiece, Kind, PagePassages, Passage, PassageVector, Passages, Said, cut_page,
};

use super::queue::{PATIENCE, Step};
use super::{Shared, now};
use crate::{CpuPanic, Lane};

/// How often everything that is stored is read, to find what is damaged.
const LOOKED_THROUGH: Duration = Duration::from_hours(24);

/// After so many pages in a row that failed the worker rests as well, and how long at most. A block of the table that is lost
/// is twenty pages.
const IN_A_ROW: u32 = 100;
const LONGEST_REST: Duration = Duration::from_mins(10);

/// Why nothing can be done at the moment.
#[derive(Debug, thiserror::Error)]
enum Trouble {
    #[error(transparent)]
    Database(#[from] DbError),
    /// The disk with the model.
    #[error(transparent)]
    Model(NoVector),
    #[error(transparent)]
    Cpu(#[from] CpuPanic),
}

impl Trouble {
    /// Whether nothing else would go any better. Otherwise it is about one page, or one workspace.
    fn is_everywhere(&self) -> bool {
        match self {
            Self::Database(DbError::Unavailable(_)) | Self::Model(_) => true,
            Self::Database(
                DbError::OutcomeUnknown(_)
                | DbError::Constraint { .. }
                | DbError::Refused(_)
                | DbError::RefusedNamed { .. }
                | DbError::Internal(_),
            )
            | Self::Cpu(_) => false,
        }
    }
}

struct Worker<'a> {
    shared: &'a Shared,
    model: &'a Arc<dyn Embed>,
    /// When each workspace was looked through for what is damaged.
    looked: HashMap<WorkspaceId, Instant>,
    /// How many pages could not be read one after the other.
    failures: u32,
}

/// Goes on until somebody stops it.
pub(super) async fn work(shared: &Shared, model: &Arc<dyn Embed>) {
    let mut worker = Worker {
        shared,
        model,
        looked: HashMap::new(),
        failures: 0,
    };
    shared.queue().find_all();
    loop {
        worker.step().await;
    }
}

impl Worker<'_> {
    fn db(&self) -> &Db {
        &self.shared.db
    }

    /// Every workspace that there is now. Whoever makes one later is heard of, unless commits are missed.
    async fn find_workspaces(&self) {
        match in_time(self.db().all_workspaces()).await {
            Ok(all) => {
                let mut queue = self.shared.queue();
                all.into_iter().for_each(|it| queue.compare(it, now()));
            }
            Err(error) => {
                self.shared.queue().find_all();
                rest_after(&error.into()).await;
            }
        }
    }

    async fn step(&mut self) {
        let step = self.shared.queue().next(now());
        match step {
            Step::Wait(until) => self.wait(until).await,
            Step::Find => self.find_workspaces().await,
            Step::Compare(workspace) => match self.compare(workspace).await {
                Ok(()) => {}
                Err(trouble) if trouble.is_everywhere() => {
                    self.shared.queue().compare(workspace, now());
                    rest_after(&trouble).await;
                }
                Err(trouble) => {
                    tracing::warn!(error = ?trouble, workspace = %workspace.0, "search by meaning cannot compare a workspace, and tries again later");
                    self.shared.queue().not_compared(workspace, now());
                }
            },
            Step::Read(workspace, page) => match self.read(workspace, page).await {
                Ok(()) => {
                    self.failures = 0;
                    self.shared.queue().done(workspace, page);
                }
                Err(trouble) if trouble.is_everywhere() => {
                    self.shared.queue().put_back(workspace, page);
                    rest_after(&trouble).await;
                }
                Err(trouble) => {
                    tracing::warn!(error = ?trouble, page = %page.0, "search by meaning cannot read a page, and tries again later");
                    self.shared.queue().failed(workspace, page, now());
                    self.failures += 1;
                    // Not one page is to blame, but nobody can say what is: a disk that has lost the block into which Postgres
                    // wants to write every new row. To read all pages for nothing would keep a processor busy for good.
                    if let Some(times) = self.failures.checked_sub(IN_A_ROW) {
                        sleep(PATIENCE.after(times + 1).min(LONGEST_REST)).await;
                    }
                }
            },
        }
    }

    async fn wait(&self, until: Option<Instant>) {
        let due = async {
            match until {
                Some(until) => sleep_until(until).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            () = due => {}
            () = self.shared.more.notified() => {}
        }
    }

    async fn compare(&mut self, workspace: WorkspaceId) -> Result<(), Trouble> {
        let is_fresh = |at: &Instant| at.elapsed() < LOOKED_THROUGH;
        if !self.looked.get(&workspace).is_some_and(is_fresh) {
            self.forget_damaged(workspace).await?;
            self.looked.insert(workspace, now());
        }
        let limit = self.shared.queue().wanted(workspace);
        let unread = self
            .db()
            .pages_without_meaning(workspace, self.model.made_by(), limit);
        let unread = in_time(unread).await?;
        self.shared.queue().found(workspace, unread, now());
        Ok(())
    }

    /// What is stored and cannot be read is made anew, whether somebody searches there or not.
    async fn forget_damaged(&self, workspace: WorkspaceId) -> Result<(), Trouble> {
        let mut after = None;
        while let Some((last, damaged)) =
            in_time(self.db().damaged_meanings(workspace, after)).await?
        {
            after = Some(last);
            for page in damaged {
                tracing::warn!(page = %page.0, "what is stored of the meaning of a page is damaged, and is made anew");
                // One at a time: Postgres may not even be able to take it away. Then nor can it store another one, and the page
                // is tried again later.
                let forgotten = in_time(self.db().forget_meanings(workspace, &[page])).await;
                match forgotten.map_err(Trouble::from) {
                    Err(trouble) if trouble.is_everywhere() => return Err(trouble),
                    Ok(()) | Err(_) => {}
                }
            }
        }
        Ok(())
    }

    async fn read(&self, workspace: WorkspaceId, page: PageId) -> Result<(), Trouble> {
        let made_by = self.model.made_by();
        let read = in_time(self.db().page_to_read(workspace, page, made_by)).await?;
        let Some(read) = read.filter(|read| !read.is_read) else {
            return Ok(());
        };
        let version = read.version;
        let (pieces, before) = self.cut(read).await?;
        let of_before = before.as_ref();
        let text = self.read_pieces(pieces.text, of_before.map(|it| &it.text));
        let text = text.await?;
        let comments = self.read_pieces(pieces.comments, of_before.map(|it| &it.comments));
        let passages = PagePassages {
            text,
            comments: comments.await?,
        };
        if before.as_ref() == Some(&passages) {
            in_time(self.db().keep_meaning(workspace, page, version, made_by)).await?;
            self.renew(workspace, page, passages);
            return Ok(());
        }
        let new = NewMeaning {
            version,
            made_by,
            passages: &passages,
        };
        if in_time(self.db().store_meaning(workspace, page, new)).await? {
            self.renew(workspace, page, passages);
        }
        Ok(())
    }

    fn renew(&self, workspace: WorkspaceId, page: PageId, passages: PagePassages) {
        let PagePassages { text, comments } = passages;
        self.shared.texts.renew(workspace, page, text);
        self.shared.comments.renew(workspace, page, comments);
    }

    /// The pieces of a page, and what is known of it.
    async fn cut(&self, read: PageToRead) -> Result<(CutPage, Option<PagePassages>), Trouble> {
        let cut = move || {
            let comments = read.comments.iter().map(String::as_str);
            let pieces = cut_page(&read.title, read.text.lines(), comments);
            (pieces, read.before)
        };
        Ok(self.shared.cpu.run(Lane::Meaning, cut).await?)
    }

    /// What is known of a piece is taken over, and only the others are computed. Two pieces that say the same, such as two
    /// comments "Done", are one here: they have one hash, by which the parts of a long piece are found together.
    async fn read_pieces<K: Kind>(
        &self,
        pieces: Vec<CutPiece<K>>,
        before: Option<&Passages<K>>,
    ) -> Result<Passages<K>, Trouble> {
        let mut passages = Passages::default();
        let mut read = HashSet::new();
        for CutPiece { hash, said } in pieces {
            if !read.insert(hash) {
                continue;
            }
            let known = before.into_iter().flat_map(|before| before.vectors(hash));
            let mut vectors: Vec<PassageVector> = known.cloned().collect();
            if vectors.is_empty() {
                vectors = self.compute_all(said).await?;
            }
            let vectors = vectors.into_iter();
            passages
                .0
                .extend(vectors.map(|vector| Passage { hash, vector }));
        }
        Ok(passages)
    }

    /// The numbers of a piece, in several parts if the model cannot read it at once. None if it fails at it: the page is
    /// read without that piece, or nobody would ever get past it.
    async fn compute_all(&self, said: Said) -> Result<Vec<PassageVector>, Trouble> {
        let mut vectors = Vec::new();
        let mut left = vec![said];
        while let Some(said) = left.pop() {
            match self.compute(&said).await? {
                Ok(Read::Whole(vector)) => vectors.push(*vector),
                Ok(Read::TooLong) => {
                    let parts = said.divided().into_iter().flatten();
                    left.extend(parts.rev());
                }
                Err(error @ NoVector::Table(_)) => return Err(Trouble::Model(error)),
                Err(error @ (NoVector::Failed(_) | NoVector::NoDirection(_))) => {
                    tracing::warn!(%error, "a piece of a page is left out of search by meaning");
                }
            }
        }
        Ok(vectors)
    }

    async fn compute(&self, said: &Said) -> Result<Result<Read, NoVector>, Trouble> {
        let (model, said) = (Arc::clone(self.model), said.clone());
        let compute = move || {
            let began = Clock::now();
            (model.passage(&said), began.elapsed())
        };
        let (computed, took) = self.shared.cpu.run(Lane::Meaning, compute).await?;
        if self.shared.rests {
            sleep(took).await;
        }
        Ok(computed)
    }
}

async fn rest_after(trouble: &Trouble) {
    tracing::warn!(error = ?trouble, "search by meaning cannot go on, and tries again");
    sleep(PATIENCE.again).await;
}
