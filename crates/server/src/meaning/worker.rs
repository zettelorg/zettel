//! Reads one page after the other.
//!
//! Only pieces that say something new are computed: one at a time by the model of this server, and a few at a time by one of
//! somebody else ([`Reader::at_once`]). A question of somebody goes before the next ones.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::Duration;

use tokio::time::{Instant, sleep, sleep_until};
use zettel_api::{PageId, WorkspaceId};
use zettel_db::meaning::{NewMeaning, PageToRead, ReadSpaces};
use zettel_db::{Db, in_time};
use zettel_meaning::{
    CutPage, CutPiece, Kind, MadeBy, PagePassages, PassageVector, Passages, Said, cut_page,
};

use super::begun::{Begun, TOO_MANY, Unfinished};
use super::queue::{PATIENCE, Step};
use super::reader::{Reader, Reading, Trouble};
use super::{Shared, now};
use crate::Lane;

/// Parts of pieces, each with the place of its piece.
type Placed = Vec<(usize, Said)>;

/// What is to be done about a piece that the model was given.
enum Judged {
    Done,
    /// The page is tried again later for it.
    Failed,
    TooLong((usize, Said)),
}

/// How often everything that is stored is read, to find what is damaged.
const LOOKED_THROUGH: Duration = Duration::from_hours(24);

/// After so many pages in a row that failed the worker rests as well, and how long at most. A block of the table that is lost
/// is twenty pages.
const IN_A_ROW: u32 = 100;
const LONGEST_REST: Duration = Duration::from_mins(10);

struct Worker<'a> {
    shared: &'a Shared,
    reader: &'a Reader,
    /// When each workspace was looked through for what is damaged.
    looked: HashMap<WorkspaceId, Instant>,
    /// How many pages could not be read one after the other.
    failures: u32,
    /// What is known of pages that are not done.
    begun: Unfinished,
}

/// Goes on until somebody stops it.
pub(super) async fn work(shared: &Shared, reader: &Reader) {
    let mut worker = Worker {
        shared,
        reader,
        looked: HashMap::new(),
        failures: 0,
        begun: Unfinished::default(),
    };
    shared.queue().begin_anew();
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
                self.rest_after(&error.into()).await;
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
                    self.rest_after(&trouble).await;
                }
                Err(trouble) => {
                    tracing::warn!(error = ?trouble, workspace = %workspace.0, "search by meaning cannot compare a workspace, and tries again later");
                    self.shared.queue().not_compared(workspace, now());
                }
            },
            Step::Read(workspace, page) => match self.read(workspace, page).await {
                // What was closed or deleted while it was read is read no further, and is done.
                Ok(()) | Err(Trouble::NotForIt) => {
                    self.begun.forget(page);
                    self.failures = 0;
                    let is_through = self.shared.queue().done(workspace, page);
                    if is_through && !self.shared.readers.is_done(workspace) {
                        // Perhaps that was all, and then this model answers there.
                        self.shared.queue().compare(workspace, now());
                    }
                }
                Err(trouble) if trouble.is_everywhere() => {
                    self.shared.queue().put_back(workspace, page);
                    self.rest_after(&trouble).await;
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
        let unread = self.db().pages_without_meaning(workspace, self.of(), limit);
        let unread = in_time(unread).await?;
        let found = self.shared.queue().found(workspace, unread, now());
        if found.is_all_read() && !self.shared.readers.is_done(workspace) {
            self.finish(workspace).await?;
        }
        Ok(())
    }

    /// This model has read all of a workspace, and answers there from now on. If that cannot be stored, the workspace is compared
    /// again later.
    async fn finish(&self, workspace: WorkspaceId) -> Result<(), Trouble> {
        let (made_by, _) = self.of();
        in_time(self.db().note_workspace_done(workspace, made_by)).await?;
        self.shared.readers.finish(workspace);
        Ok(())
    }

    fn of(&self) -> (MadeBy, ReadSpaces) {
        (self.reader.made_by(), self.reader.spaces())
    }

    /// Leaves everything alone for a while, or as long as somebody else's model is left alone.
    async fn rest_after(&self, trouble: &Trouble) {
        match trouble {
            // What a provider says can have the text of a page in it.
            Trouble::Away(stuck) => {
                tracing::warn!(error = %stuck, "the model of somebody else does not read, and is asked again later");
            }
            Trouble::NotWanted => {
                // Nobody here has heard of it.
                self.shared.readers.again.notify_one();
            }
            Trouble::Database(_)
            | Trouble::Model(_)
            | Trouble::Cpu(_)
            | Trouble::NotForIt
            | Trouble::Piece => {
                tracing::warn!(error = ?trouble, "search by meaning cannot go on, and tries again");
            }
        }
        match self.reader.rests_until() {
            Some(until) => sleep_until(until).await,
            None => sleep(PATIENCE.again).await,
        }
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

    async fn read(&mut self, workspace: WorkspaceId, page: PageId) -> Result<(), Trouble> {
        let made_by = self.reader.made_by();
        let read = in_time(self.db().page_to_read(workspace, page, self.of())).await?;
        let Some(read) = read.filter(|read| !read.is_read) else {
            return Ok(());
        };
        let version = read.version;
        let (pieces, before) = self.cut(read).await?;
        let of_before = before.as_ref();
        let text = self.read_pieces((workspace, page), pieces.text, of_before.map(|it| &it.text));
        let text = text.await?;
        let comments = of_before.map(|it| &it.comments);
        let comments = self.read_pieces((workspace, page), pieces.comments, comments);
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
        &mut self,
        of: (WorkspaceId, PageId),
        pieces: Vec<CutPiece<K>>,
        before: Option<&Passages<K>>,
    ) -> Result<Passages<K>, Trouble> {
        let mut seen = HashSet::new();
        let mut vectors = Vec::new();
        let (mut places, mut new) = (Vec::new(), Vec::new());
        for CutPiece { hash, said } in pieces {
            if !seen.insert(hash) {
                continue;
            }
            let known = before.into_iter().flat_map(|before| before.vectors(hash));
            let known: Vec<PassageVector> = known.collect();
            if known.is_empty() {
                places.push(vectors.len());
                new.push(said);
            }
            vectors.push((hash, known));
        }
        for (place, computed) in places.into_iter().zip(self.compute_all(of, new).await?) {
            if let Some((_, vectors)) = vectors.get_mut(place) {
                *vectors = computed;
            }
        }
        let mut passages = Passages::none(self.reader.made_by());
        for (hash, vectors) in vectors {
            for vector in vectors {
                // Both are of this model.
                passages
                    .push(hash, &vector)
                    .map_err(|error| Trouble::Model(error.into()))?;
            }
        }
        Ok(passages)
    }

    /// The numbers of each of these pieces, in several parts if the model cannot read it at once. None for one that it never has
    /// numbers for: the page is read without it, or nobody would ever get past it.
    ///
    /// What was computed is kept if the page is not done: it is tried again later, and not from the beginning.
    async fn compute_all(
        &mut self,
        of: (WorkspaceId, PageId),
        said: Vec<Said>,
    ) -> Result<Vec<Vec<PassageVector>>, Trouble> {
        let mut vectors = vec![Vec::new(); said.len()];
        let mut left: VecDeque<(usize, Said)> = said.into_iter().enumerate().collect();
        let mut failed = 0;
        while !left.is_empty() {
            let (some, mut too_long) = self.next_ones(of.1, &mut left, &mut vectors);
            let (places, some): (Vec<usize>, Vec<Said>) = some.into_iter().unzip();
            let readings = self.ask(of, &some).await?;
            for ((place, said), reading) in places.into_iter().zip(some).zip(readings) {
                match self.judge(of.1, (place, said), reading, &mut vectors) {
                    Judged::Done => {}
                    Judged::Failed => failed += 1,
                    Judged::TooLong(placed) => too_long.push(placed),
                }
            }
            if failed >= TOO_MANY {
                if self.begun.break_off(of.1) {
                    return Err(Trouble::Piece);
                }
                // Whatever is left of it is given up.
                failed = 0;
            }
            for (place, said) in too_long.into_iter().rev() {
                let parts = said.divided().into_iter().flatten();
                parts.rev().for_each(|part| left.push_front((place, part)));
            }
        }
        if failed > 0 {
            return Err(Trouble::Piece);
        }
        Ok(vectors)
    }

    async fn ask(&self, of: (WorkspaceId, PageId), some: &[Said]) -> Result<Vec<Reading>, Trouble> {
        if some.is_empty() {
            return Ok(Vec::new());
        }
        self.reader.read(of, some).await
    }

    /// Puts what came of a piece in its place.
    fn judge(
        &mut self,
        page: PageId,
        (place, said): (usize, Said),
        reading: Reading,
        vectors: &mut [Vec<PassageVector>],
    ) -> Judged {
        match reading {
            Reading::Whole(vector) => {
                if let Some(vectors) = vectors.get_mut(place) {
                    vectors.push((*vector).clone());
                }
                self.begun.computed(page, said, *vector);
            }
            Reading::TooLong => return Judged::TooLong((place, said)),
            Reading::LeftOut(error) => {
                tracing::warn!(%error, "a piece of a page is left out of search by meaning");
            }
            Reading::Failed if self.begun.failed(page, said) => return Judged::Failed,
            Reading::Failed | Reading::NotAsked => {}
        }
        Judged::Done
    }

    /// Takes the next ones to compute, and apart from those the ones that are too long. What is known of a try before is put in
    /// its place at once.
    fn next_ones(
        &self,
        page: PageId,
        left: &mut VecDeque<(usize, Said)>,
        vectors: &mut [Vec<PassageVector>],
    ) -> (Placed, Placed) {
        let (mut some, mut too_long) = (Vec::new(), Vec::new());
        while some.len() + too_long.len() < self.reader.at_once().max(1)
            && let Some((place, said)) = left.pop_front()
        {
            match self.begun.known(page, &said) {
                Some(Begun::Computed(vector)) => {
                    if let Some(vectors) = vectors.get_mut(place) {
                        vectors.push(vector.clone());
                    }
                }
                Some(Begun::GivenUp) => {}
                None if self.reader.is_too_long(&said) => too_long.push((place, said)),
                None => some.push((place, said)),
            }
        }
        (some, too_long)
    }
}
