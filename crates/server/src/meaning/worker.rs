//! Reads one page after the other.
//!
//! Only pieces that say something new are computed, one at a time, each in a turn of its own on the processor
//! ([`Lane::Meaning`]): so a question of somebody goes before the next piece.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant as Clock};

use tokio::time::{Instant, sleep, sleep_until};
use zettel_api::{PageId, WorkspaceId};
use zettel_db::meaning::{NewMeaning, PageToRead};
use zettel_db::{Db, DbError, Walk, in_time};
use zettel_embed::{Embed, NoVector, Read};
use zettel_meaning::{
    CutPage, CutPiece, Kind, PagePassages, Passage, PassageVector, Passages, Said, cut_page,
};

use super::queue::{MOST, PATIENCE, Step};
use super::{Shared, now};
use crate::{CpuPanic, Lane};

/// How often everything that is stored is read, to find what is damaged.
const LOOKED_THROUGH: Duration = Duration::from_hours(24);
/// How many pages of it at once.
const PART: u32 = 500;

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

struct Worker<'a> {
    shared: &'a Shared,
    model: &'a Arc<dyn Embed>,
    /// When each workspace was looked through for what is damaged.
    looked: HashMap<WorkspaceId, Instant>,
}

/// Goes on until somebody stops it.
pub(super) async fn work(shared: &Shared, model: &Arc<dyn Embed>) {
    let mut worker = Worker {
        shared,
        model,
        looked: HashMap::new(),
    };
    worker.find_workspaces().await;
    loop {
        worker.step().await;
    }
}

impl Worker<'_> {
    fn db(&self) -> &Db {
        &self.shared.db
    }

    /// Every workspace that there is now. Whoever makes one later is heard of.
    async fn find_workspaces(&self) {
        loop {
            match in_time(self.db().all_workspaces()).await {
                Ok(all) => {
                    let mut queue = self.shared.queue();
                    all.into_iter().for_each(|it| queue.compare(it, now()));
                    return;
                }
                Err(error) => rest_after(&error.into()).await,
            }
        }
    }

    async fn step(&mut self) {
        let step = self.shared.queue().next(now());
        match step {
            Step::Wait(until) => self.wait(until).await,
            Step::Compare(workspace) => {
                if let Err(trouble) = self.compare(workspace).await {
                    self.shared.queue().compare(workspace, now());
                    rest_after(&trouble).await;
                }
            }
            Step::Read(workspace, page) => {
                if let Err(trouble) = self.read(workspace, page).await {
                    self.shared.queue().put_back(workspace, page);
                    rest_after(&trouble).await;
                }
            }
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
        let limit = u32::try_from(MOST).unwrap_or(u32::MAX);
        let unread = self
            .db()
            .pages_without_meaning(workspace, self.model.made_by(), limit);
        let unread = in_time(unread).await?;
        self.shared.queue().found(workspace, unread, now());
        Ok(())
    }

    /// What is stored and cannot be read is made anew, whether somebody searches there or not.
    async fn forget_damaged(&self, workspace: WorkspaceId) -> Result<(), Trouble> {
        let mut walk = Walk::through(workspace);
        while let Some(part) = in_time(self.db().inspect_meanings(&mut walk, PART)).await? {
            if !part.damaged.is_empty() {
                let count = part.damaged.len();
                tracing::warn!(
                    count,
                    "what is stored of the meaning of some pages is damaged, and is made anew"
                );
                in_time(self.db().forget_meanings(workspace, &part.damaged)).await?;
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
            return Ok(());
        }
        let new = NewMeaning {
            version,
            made_by,
            passages: &passages,
        };
        if in_time(self.db().store_meaning(workspace, page, new)).await? {
            self.shared.cache.renew(workspace, page, passages);
        }
        Ok(())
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

    /// What is known of a piece is taken over, and only the others are computed.
    async fn read_pieces<K: Kind>(
        &self,
        pieces: Vec<CutPiece<K>>,
        before: Option<&Passages<K>>,
    ) -> Result<Passages<K>, Trouble> {
        let mut passages = Passages::default();
        for CutPiece { hash, said } in pieces {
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
