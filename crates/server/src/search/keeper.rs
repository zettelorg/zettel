//! Whoever keeps the index of one workspace as the database is.
//!
//! There is one keeper for each index that is open, and nobody else writes in it. It opens the index, or makes
//! one, compares it with the database, and then reads whatever changes. What an index has of a page is marked
//! with the version of the page. So nothing is lost when a server is killed: what is missing is found when the
//! index is opened again.

use std::sync::Arc;
use std::time::Duration;

use time::OffsetDateTime;
use tokio::time::Instant;
use zettel_api::PageId;
use zettel_db::in_time;
use zettel_index::{Broken, Cause, Index};

use super::copy::{Copy, Difference, Role, Store, Trouble};
use super::desk::{BATCH, Desk, Job, Progress, Rebuild, Standing};
use super::opening::{Lives, make, open_or_make};
use super::place::IndexFolder;
use super::shared::Shared;

/// After so many failures in a row to write, the index is made anew beside the old one.
const HOPELESS: usize = 5;
/// An index that lacks more than one page in so many is of no use if it cannot be written.
const NEARLY: usize = 10;
/// How often an open index is compared with the database, whatever was heard. Nothing should be found.
const COMPARED: Duration = Duration::from_hours(1);
/// How often to look whether the index is still used.
const LOOK: Duration = Duration::from_secs(30);

#[derive(Debug)]
struct Keeper {
    shared: Arc<Shared>,
    desk: Arc<Desk>,
    /// `None` for an index in memory.
    folder: Option<IndexFolder>,
    live: Option<Live>,
    next: Option<Next>,
    /// What there is cannot be opened as it is.
    begins_anew: bool,
}

/// The index that everybody searches in.
#[derive(Debug)]
struct Live {
    copy: Copy,
    /// How many pages the backlog had when it began.
    all: usize,
    compared: Instant,
    /// The one before it was thrown away.
    is_remade: bool,
    /// It could not be written the last time.
    is_stuck: bool,
    /// It has, or had, nearly every page.
    is_filled: bool,
    /// It could not be written before it had them. Then it says nothing about what there is.
    is_of_no_use: bool,
}

/// The index that will take its place.
#[derive(Debug)]
struct Next {
    copy: Copy,
    all: usize,
}

/// What to do after a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum After {
    GoOn,
    /// There is nothing to do.
    Rest,
    End,
}

/// Which index something failed in.
#[derive(Debug)]
enum Failed {
    Live(Trouble),
    Next(Trouble),
}

/// Keeps the index of a workspace until nobody uses it for a while, or the server stops.
pub(super) async fn keep(shared: Arc<Shared>, desk: Arc<Desk>) {
    let keeper = Keeper {
        shared: Arc::clone(&shared),
        desk: Arc::clone(&desk),
        folder: None,
        live: None,
        next: None,
        begins_anew: false,
    };
    // `None`: the server stops. What was not stored is found at the next start.
    let _: Option<()> = shared.stop.run_until_cancelled(keeper.run()).await;
    desk.abandon();
    shared.forget(&desk);
}

impl Keeper {
    async fn run(mut self) {
        let mut failures = 0;
        loop {
            match self.step().await {
                Ok(After::GoOn) => {
                    failures = 0;
                    self.tell_trouble(false);
                }
                Ok(After::End) => return,
                Ok(After::Rest) => {
                    if self.rest().await == After::End {
                        return;
                    }
                }
                Err(failed) => {
                    self.recover(failed, failures).await;
                    let again = &self.shared.patience.again;
                    let wait = again.get(failures).or(again.last());
                    tokio::time::sleep(wait.copied().unwrap_or_default()).await;
                    failures += 1;
                }
            }
        }
    }

    async fn step(&mut self) -> Result<After, Failed> {
        if self.live.is_none() && !self.desk.is_to_go() {
            self.open().await.map_err(Failed::Live)?;
            return Ok(After::GoOn);
        }
        match self.desk.take() {
            Some(Job::Remove) => {
                self.remove().await;
                return Ok(After::End);
            }
            Some(Job::Replace) => self.give_up().await,
            Some(Job::Compare) => self.compare().await.map_err(Failed::Live)?,
            Some(Job::Rebuild) => self.begin_next().await.map_err(Failed::Next)?,
            Some(Job::Read(pages)) => self.read(pages).await.map_err(Failed::Live)?,
            Some(Job::Hurry(pages)) => {
                self.read(pages).await.map_err(Failed::Live)?;
                // Others would never see the end of an import while somebody changes and searches all the time. The
                // desk may have more to do, so this is no reason to rest.
                self.go_on().await?;
            }
            None => return self.go_on().await,
        }
        Ok(After::GoOn)
    }

    /// Reads one more batch of what is left from before.
    async fn go_on(&mut self) -> Result<After, Failed> {
        if self.is_stuck_beside_next() {
            self.build_next().await.map_err(Failed::Next)?;
            return Ok(After::GoOn);
        }
        if self.read_backlog().await.map_err(Failed::Live)? {
            return Ok(After::GoOn);
        }
        if self.next.is_some() {
            self.build_next().await.map_err(Failed::Next)?;
            return Ok(After::GoOn);
        }
        Ok(After::Rest)
    }

    // ── The index that is searched ─────────────────────────────────────────────────────────────────

    /// Opens the index, or makes an empty one, and lets everybody search in it.
    async fn open(&mut self) -> Result<(), Trouble> {
        let folder = self.shared.folder().await;
        self.folder = folder.map(|folder| folder.index(self.desk.workspace));
        let (folder, anew) = (self.folder.clone(), self.begins_anew);
        let opened = self
            .shared
            .index_work(move || open_or_make(folder.as_ref(), anew));
        let (index, reason, lives) = opened.await??;
        if let Some(reason) = reason {
            let workspace = self.desk.workspace.0;
            tracing::info!(%workspace, ?reason, "the search index is made anew");
        }
        if lives == Lives::InMemory {
            self.folder = None;
        }
        let is_remade = std::mem::take(&mut self.begins_anew);
        self.serve(Arc::new(index), is_remade).await
    }

    /// Puts an index on the desk. Nobody searches in it before it is known in what it differs from the database;
    /// and if that is little, not before that is read.
    async fn serve(&mut self, index: Arc<Index>, is_remade: bool) -> Result<(), Trouble> {
        let workspace = self.desk.workspace;
        self.shared.db.follow_moves(workspace);
        self.live = Some(Live {
            copy: Copy::new(Arc::clone(&index), workspace, Role::Everybody),
            all: 0,
            compared: Instant::now(),
            is_remade,
            is_stuck: false,
            is_filled: false,
            is_of_no_use: false,
        });
        self.desk.put(Some(index));
        self.compare().await
    }

    /// Finds out in what the index differs from the database, whatever was heard.
    async fn compare(&mut self) -> Result<(), Trouble> {
        let compared = self.try_compare().await;
        if compared.is_err() {
            self.desk.is_unsure();
        }
        compared
    }

    async fn try_compare(&mut self) -> Result<(), Trouble> {
        let Some(live) = &mut self.live else {
            return Ok(());
        };
        let difference = live.copy.compare(&self.shared).await?;
        live.compared = Instant::now();
        live.copy.backlog = difference.backlog();
        live.all = live.copy.backlog.len();
        live.is_filled |= live.all * NEARLY <= difference.known;
        let Difference { since, other, .. } = difference;
        let mut unread = other;
        let mut read = Ok(());
        let waits_for_next = live.is_stuck && self.next.is_some();
        if (1..=BATCH).contains(&live.all) && !waits_for_next {
            let batch = live.copy.next_batch(true);
            let batch = batch.map_or_else(Vec::new, |(pages, _)| pages);
            let beside = self.next.as_mut().map(|next| &mut next.copy);
            let shared = &self.shared;
            read = live.copy.read(shared, batch, Store::Now, beside).await;
            if read.is_ok() {
                live.is_stuck = false;
                self.desk.is_written(OffsetDateTime::now_utc().into());
                let (_, lists) = live.copy.lacks();
                // What did not fit in one go. It does no harm to name a page that has been read.
                unread.retain(|it| it.list.is_some_and(|list| lists.contains(&list)));
            }
        }
        let workspace = self.desk.workspace;
        // First whoever can read a missing page is told. Nobody waits any more for their own ones after the other.
        self.tell_standing();
        self.shared.db.have_compared(workspace, unread, since);
        self.desk.tell();
        read
    }

    async fn read(&mut self, pages: Vec<PageId>) -> Result<(), Trouble> {
        if self.is_stuck_beside_next() {
            self.are_missing(&pages).await;
            return Ok(());
        }
        // An index that is being made gets them at its end, when it is compared.
        if let Some(live) = &mut self.live {
            let beside = self.next.as_mut().map(|next| &mut next.copy);
            let shared = &self.shared;
            live.copy.read(shared, pages, Store::Now, beside).await?;
            live.is_stuck = false;
            self.desk.is_written(OffsetDateTime::now_utc().into());
            self.tell_standing();
        }
        self.share_writer().await
    }

    /// `false` if there is no backlog.
    async fn read_backlog(&mut self) -> Result<bool, Trouble> {
        let Some(live) = &mut self.live else {
            return Ok(false);
        };
        let is_wanted = self.shared.room.is_wanted();
        let Some((pages, store)) = live.copy.next_batch(is_wanted) else {
            return Ok(false);
        };
        let beside = self.next.as_mut().map(|next| &mut next.copy);
        live.copy.read(&self.shared, pages, store, beside).await?;
        if store == Store::Now {
            live.is_stuck = false;
        }
        self.tell_standing();
        if store == Store::Now {
            self.desk.is_written(OffsetDateTime::now_utc().into());
            self.share_writer().await?;
        }
        Ok(true)
    }

    /// Lets go of the writer if somebody else waits for one.
    async fn share_writer(&mut self) -> Result<(), Trouble> {
        match &mut self.live {
            Some(live) if self.shared.room.is_wanted() => {
                live.copy.close_writer(&self.shared).await
            }
            Some(_) | None => Ok(()),
        }
    }

    /// Whether the index that is searched cannot be written, and another one is being made. Then that one goes first:
    /// whoever waited for the old one would never come to it.
    fn is_stuck_beside_next(&self) -> bool {
        self.next.is_some() && self.live.as_ref().is_some_and(|live| live.is_stuck)
    }

    fn tell_standing(&mut self) {
        let Some(live) = &mut self.live else {
            return;
        };
        let (left, lists) = live.copy.lacks();
        live.is_filled |= left == 0;
        live.is_of_no_use &= !live.is_filled;
        self.desk.stands(match left {
            0 => Standing::Whole,
            left => Standing::Behind {
                progress: Progress {
                    done: live.all.saturating_sub(left),
                    all: live.all.max(left),
                },
                lists: Arc::new(lists),
            },
        });
    }

    // ── The index that is made beside it ───────────────────────────────────────────────────────────

    /// Begins to make the index anew.
    async fn begin_next(&mut self) -> Result<(), Trouble> {
        self.desk
            .rebuilds(Rebuild::Running(Progress { done: 0, all: 1 }));
        let folder = self.folder.clone();
        let made = self.shared.index_work(move || match folder {
            Some(folder) => make(&folder.next),
            None => Ok(Index::in_memory()?),
        });
        let index = Arc::new(made.await??);
        let mut copy = Copy::new(index, self.desk.workspace, Role::Nobody);
        copy.backlog = copy.compare(&self.shared).await?.backlog();
        let all = copy.backlog.len();
        self.next = Some(Next { copy, all });
        Ok(())
    }

    /// Reads one more batch into it, or puts it in the place of the other one.
    async fn build_next(&mut self) -> Result<(), Trouble> {
        let Some(next) = &mut self.next else {
            return Ok(());
        };
        let is_wanted = self.shared.room.is_wanted();
        if let Some((pages, store)) = next.copy.next_batch(is_wanted) {
            let beside = self.live.as_mut().map(|live| &mut live.copy);
            next.copy.read(&self.shared, pages, store, beside).await?;
            let done = next.all.saturating_sub(next.copy.backlog.len());
            let all = next.all.max(1);
            self.desk.rebuilds(Rebuild::Running(Progress { done, all }));
            if store == Store::Now && self.shared.room.is_wanted() {
                next.copy.close_writer(&self.shared).await?;
            }
            return Ok(());
        }
        // This finds what changed meanwhile. A little is left for the comparison after the change.
        let missing = next.copy.compare(&self.shared).await?.backlog();
        if missing.len() > BATCH {
            next.copy.backlog = missing;
            return Ok(());
        }
        self.change_over().await
    }

    /// The new index takes the place of the old one. What it does not have is found by the comparison.
    async fn change_over(&mut self) -> Result<(), Trouble> {
        let (Some(mut next), Some(live)) = (self.next.take(), &mut self.live) else {
            return Ok(());
        };
        next.copy.close_writer(&self.shared).await?;
        let Some(folder) = self.folder.clone() else {
            let index = Arc::clone(&next.copy.index);
            self.desk.rebuilds(Rebuild::No);
            return self.serve(index, false).await;
        };
        // Whoever has it open while it gets its name could not write in it. And the writer of the old one has to
        // have ended: it would write its lists over those of the new one.
        drop(next);
        let ended = live.copy.end_writer().await;
        let swapped = self.shared.index_work(move || folder.swap(&ended));
        let swapped = swapped.await;
        // Whichever is there now is opened as at the start. Until then everybody searches in the old one.
        self.live = None;
        self.desk.rebuilds(Rebuild::No);
        Ok(swapped?.map_err(anyhow::Error::from)?)
    }

    // ── Trouble, rest and the end ──────────────────────────────────────────────────────────────────

    /// Lets go of the index as it is, to begin with an empty one.
    async fn give_up(&mut self) {
        self.desk.put(None);
        if let Some(live) = &mut self.live {
            live.copy.end_writer().await;
        }
        self.live = None;
        self.begins_anew = true;
    }

    async fn recover(&mut self, failed: Failed, failures: usize) {
        self.try_recover(failed, failures).await;
        self.tell_trouble(true);
    }

    /// Whether something went wrong and is tried again, and whether anybody can search until then. If not, they are told
    /// so at once: to wait for it could take for ever.
    fn tell_trouble(&self, is_in_trouble: bool) {
        let can_search = match &self.live {
            Some(live) => !live.is_of_no_use,
            // One that is thrown away has a new one in a moment.
            None => !is_in_trouble || self.begins_anew,
        };
        self.desk.is_in_trouble(is_in_trouble, can_search);
    }

    async fn try_recover(&mut self, failed: Failed, failures: usize) {
        let workspace = self.desk.workspace.0;
        match failed {
            Failed::Next(trouble) => {
                // The old one goes on, and whoever wanted another can ask again.
                let error = anyhow::Error::from(trouble);
                tracing::error!(%workspace, ?error, "a search index cannot be made anew");
                self.forget_next().await;
                self.desk.rebuilds(Rebuild::No);
            }
            Failed::Live(Trouble::Index(broken)) if self.is_lost(&broken) => {
                let error = anyhow::Error::from(broken);
                tracing::error!(%workspace, ?error, "a search index is damaged, and is made anew");
                self.give_up().await;
            }
            Failed::Live(trouble) => {
                let is_stuck = matches!(trouble, Trouble::Index(Broken::NotWritten(_)));
                if let Some(live) = self.live.as_mut().filter(|_| is_stuck) {
                    live.is_stuck = true;
                    live.is_of_no_use = !live.is_filled;
                }
                let error = anyhow::Error::from(trouble);
                tracing::error!(%workspace, ?error, "a search index is behind, and is written again later");
                self.is_behind().await;
                if is_stuck && failures == HOPELESS {
                    self.desk.ask_for_rebuild();
                }
            }
        }
    }

    /// What was read and not stored is read again, and until then everybody who can read it is told that something is
    /// missing.
    async fn is_behind(&mut self) {
        let Some(live) = &mut self.live else {
            return;
        };
        let pages = live.copy.give_back().await;
        self.are_missing(&pages).await;
    }

    async fn are_missing(&mut self, pages: &[PageId]) {
        let lists = in_time(self.shared.db.lists_of(self.desk.workspace, pages)).await;
        match (lists, &mut self.live) {
            (Ok(pages), Some(live)) => live.copy.backlog.extend(pages),
            // Then nobody can search either. The comparison finds the same pages.
            (Err(_), _) | (_, None) => self.desk.is_unsure(),
        }
        self.tell_standing();
    }

    /// Lets go of the index that is being made, and of what it takes on the disk: the old one may need that.
    async fn forget_next(&mut self) {
        if let Some(next) = &mut self.next {
            next.copy.end_writer().await;
        }
        self.next = None;
        if let Some(folder) = self.folder.clone() {
            let removed = self.shared.index_work(move || folder.clear_next()).await;
            if let Ok(Err(error)) = removed {
                tracing::warn!(%error, "an unfinished search index goes at the next start");
            }
        }
    }

    /// Whether the index is of no use any more. A panic is only a reason once: if it happens again in a new index, that
    /// is no better.
    fn is_lost(&self, broken: &Broken) -> bool {
        let is_remade = self.live.as_ref().is_some_and(|live| live.is_remade);
        match broken {
            Broken::Damaged(Cause::Panic(_)) => !is_remade,
            Broken::Damaged(_) | Broken::Elsewhere => true,
            Broken::NotWritten(_) | Broken::Unavailable(_) | Broken::TooMuch => self.is_deleted(),
        }
    }

    /// Whether somebody has deleted the files.
    fn is_deleted(&self) -> bool {
        self.folder
            .as_ref()
            .is_some_and(|folder| !folder.is_there())
    }

    /// Waits until there is something to do, and lets go of what is not used meanwhile.
    async fn rest(&mut self) -> After {
        let has_writer = self
            .live
            .as_ref()
            .is_some_and(|live| live.copy.has_writer());
        let shared = Arc::clone(&self.shared);
        let is_unused = tokio::select! {
            () = self.desk.work() => false,
            () = shared.room.wanted(), if has_writer => true,
            () = tokio::time::sleep(shared.patience.writer), if has_writer => true,
            () = tokio::time::sleep(LOOK.min(shared.patience.index)) => false,
        };
        if is_unused && let Some(live) = &mut self.live {
            if let Err(trouble) = live.copy.close_writer(&self.shared).await {
                self.recover(Failed::Live(trouble), 0).await;
            }
            return After::GoOn;
        }
        let is_due = |live: &Live| live.compared.elapsed() >= COMPARED;
        if self.live.as_ref().is_some_and(is_due) {
            self.desk.is_unsure();
        }
        let limit = if shared.is_crowded() {
            shared.patience.crowded
        } else {
            shared.patience.index
        };
        if self.desk.idle() >= limit {
            self.retire().await
        } else {
            After::GoOn
        }
    }

    /// Closes the index, unless somebody needs it again.
    async fn retire(&mut self) -> After {
        if let Some(live) = &mut self.live
            && let Err(trouble) = live.copy.close_writer(&self.shared).await
        {
            self.recover(Failed::Live(trouble), 0).await;
            return After::GoOn;
        }
        let (db, workspace) = (&self.shared.db, self.desk.workspace);
        // Before it is closed: afterwards there may be another keeper, who follows them.
        db.unfollow_moves(workspace);
        if self.desk.close() {
            return After::End;
        }
        db.follow_moves(workspace);
        self.desk.is_unsure();
        After::GoOn
    }

    /// The workspace is gone.
    async fn remove(&mut self) {
        if let Some(next) = &mut self.next {
            next.copy.end_writer().await;
        }
        if let Some(live) = &mut self.live {
            live.copy.end_writer().await;
        }
        (self.next, self.live) = (None, None);
        self.shared.db.unfollow_moves(self.desk.workspace);
        self.desk.abandon();
        if let Some(folder) = self.shared.folder().await {
            let folder = folder.index(self.desk.workspace);
            let removed = self.shared.index_work(move || folder.clear());
            if let Ok(Err(error)) = removed.await {
                tracing::warn!(%error, "the search index of a deleted workspace goes at the next start");
            }
        }
    }
}

#[cfg(test)]
#[path = "keeper_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "trouble_tests.rs"]
mod trouble_tests;
