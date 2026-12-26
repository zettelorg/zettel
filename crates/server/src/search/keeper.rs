//! Whoever keeps the index of one workspace as the database is.
//!
//! There is one keeper for each index that is open, and nobody else writes in it. It opens the index, or makes
//! one, compares it with the database, and then reads whatever changes. What an index has of a page is marked
//! with the version of the page. So nothing is lost when a server is killed: what is missing is found when the
//! index is opened again.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use time::OffsetDateTime;
use tokio::time::Instant;
use zettel_api::PageId;
use zettel_index::{Broken, Index, Opened, RebuildReason};

use super::copy::{Copy, Difference, Role, Store, Trouble};
use super::desk::{BATCH, Desk, Job, Progress, Rebuild, Standing};
use super::place::IndexFolder;
use super::shared::Shared;

/// How long to wait after something failed for the first time, the second time, and from then on.
const AGAIN: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(5),
    Duration::from_secs(30),
];
/// After so many failures in a row to write, the index is made anew beside the old one.
const HOPELESS: usize = 5;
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
                Ok(After::GoOn) => failures = 0,
                Ok(After::End) => return,
                Ok(After::Rest) => {
                    if self.rest().await == After::End {
                        return;
                    }
                }
                Err(failed) => {
                    self.recover(failed, failures).await;
                    let wait = AGAIN.get(failures).or(AGAIN.last());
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
            None => return self.go_on().await,
        }
        Ok(After::GoOn)
    }

    /// Reads one more batch of what is left from before.
    async fn go_on(&mut self) -> Result<After, Failed> {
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
        self.begins_anew = false;
        self.serve(Arc::new(index)).await
    }

    /// Puts an index on the desk. Nobody searches in it before it is known in what it differs from the database;
    /// and if that is little, not before that is read.
    async fn serve(&mut self, index: Arc<Index>) -> Result<(), Trouble> {
        let workspace = self.desk.workspace;
        self.shared.db.follow_moves(workspace);
        self.live = Some(Live {
            copy: Copy::new(Arc::clone(&index), workspace, Role::Everybody),
            all: 0,
            compared: Instant::now(),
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
        let Difference { since, other, new } = difference;
        live.compared = Instant::now();
        // The last ones are read first: those that somebody may miss, and of the others the newest.
        let gone_or_other = other.iter().map(|(page, _)| *page);
        live.copy.backlog = new.into_iter().chain(gone_or_other).collect();
        live.all = live.copy.backlog.len();
        let mut unread = other;
        let mut read = Ok(());
        if (1..=BATCH).contains(&live.all) {
            let batch = std::mem::take(&mut live.copy.backlog);
            let beside = self.next.as_mut().map(|next| &mut next.copy);
            let shared = &self.shared;
            read = live.copy.read(shared, batch, Store::Now, beside).await;
            if read.is_ok() {
                self.desk.is_written(OffsetDateTime::now_utc().into());
                unread.retain(|(page, _)| live.copy.backlog.contains(page));
            }
        }
        let workspace = self.desk.workspace;
        self.shared.db.have_compared(workspace, unread, since);
        self.tell_standing();
        self.desk.tell();
        read
    }

    async fn read(&mut self, pages: Vec<PageId>) -> Result<(), Trouble> {
        if let Some(next) = &mut self.next {
            next.copy.backlog.extend(&pages);
        }
        if let Some(live) = &mut self.live {
            let beside = self.next.as_mut().map(|next| &mut next.copy);
            let shared = &self.shared;
            live.copy.read(shared, pages, Store::Now, beside).await?;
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
        let Some((pages, store)) = live.copy.next_batch() else {
            return Ok(false);
        };
        let beside = self.next.as_mut().map(|next| &mut next.copy);
        live.copy.read(&self.shared, pages, store, beside).await?;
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
            Some(live) if self.shared.writers.are_wanted() => {
                live.copy.close_writer(&self.shared).await
            }
            Some(_) | None => Ok(()),
        }
    }

    fn tell_standing(&self) {
        let Some(live) = &self.live else {
            return;
        };
        let left = live.copy.backlog.len();
        self.desk.stands(match left {
            0 => Standing::Whole,
            left => Standing::Behind(Progress {
                done: live.all.saturating_sub(left),
                all: live.all.max(left),
            }),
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
        copy.backlog = copy.compare(&self.shared).await?.new;
        let all = copy.backlog.len();
        self.next = Some(Next { copy, all });
        Ok(())
    }

    /// Reads one more batch into it, or puts it in the place of the other one.
    async fn build_next(&mut self) -> Result<(), Trouble> {
        let Some(next) = &mut self.next else {
            return Ok(());
        };
        if let Some((pages, store)) = next.copy.next_batch() {
            let beside = self.live.as_mut().map(|live| &mut live.copy);
            next.copy.read(&self.shared, pages, store, beside).await?;
            let done = next.all.saturating_sub(next.copy.backlog.len());
            let all = next.all.max(1);
            self.desk.rebuilds(Rebuild::Running(Progress { done, all }));
            if store == Store::Now && self.shared.writers.are_wanted() {
                next.copy.close_writer(&self.shared).await?;
            }
            return Ok(());
        }
        // Whatever changed meanwhile was read as well, so nothing should be left.
        let Difference { other, new, .. } = next.copy.compare(&self.shared).await?;
        if other.len() + new.len() > BATCH {
            let other = other.into_iter().map(|(page, _)| page);
            next.copy.backlog = new.into_iter().chain(other).collect();
            return Ok(());
        }
        self.change_over().await
    }

    /// The new index takes the place of the old one. What it does not have is found by the comparison.
    async fn change_over(&mut self) -> Result<(), Trouble> {
        let Some(mut next) = self.next.take() else {
            return Ok(());
        };
        next.copy.close_writer(&self.shared).await?;
        let Some(folder) = self.folder.clone() else {
            let index = Arc::clone(&next.copy.index);
            self.desk.rebuilds(Rebuild::No);
            return self.serve(index).await;
        };
        // Whoever has it open while it gets its name could not write in it. And the writer of the old one has to
        // have ended: it would write its lists over those of the new one.
        drop(next);
        if let Some(live) = &mut self.live {
            live.copy.end_writer().await;
        }
        let swapped = self.shared.index_work(move || folder.swap());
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
        let workspace = self.desk.workspace.0;
        match failed {
            Failed::Next(trouble) => {
                // The old one goes on, and whoever wanted another can ask again.
                let error = anyhow::Error::from(trouble);
                tracing::error!(%workspace, ?error, "a search index cannot be made anew");
                if let Some(next) = &mut self.next {
                    next.copy.end_writer().await;
                }
                self.next = None;
                self.desk.rebuilds(Rebuild::No);
            }
            Failed::Live(Trouble::Index(broken))
                if matches!(broken, Broken::Damaged(_) | Broken::Elsewhere)
                    || self.is_deleted() =>
            {
                let error = anyhow::Error::from(broken);
                tracing::error!(%workspace, ?error, "a search index is damaged, and is made anew");
                self.give_up().await;
            }
            Failed::Live(trouble) => {
                let is_hopeless = matches!(trouble, Trouble::Index(Broken::NotWritten(_)))
                    && failures >= HOPELESS;
                let error = anyhow::Error::from(trouble);
                tracing::error!(%workspace, ?error, "a search index is behind, and is written again later");
                if let Some(live) = &mut self.live {
                    let pages = live.copy.give_back().await;
                    live.copy.backlog.extend(pages);
                }
                if is_hopeless {
                    self.desk.ask_for_rebuild();
                }
            }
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
            () = shared.writers.wanted(), if has_writer => true,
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

/// Where an index is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lives {
    OnDisk,
    InMemory,
}

/// The index in `folder`, or a new one and why. With `anew` whatever is there goes. If nothing can be written there,
/// it is one in memory.
fn open_or_make(
    folder: Option<&IndexFolder>,
    anew: bool,
) -> Result<(Index, Option<RebuildReason>, Lives), Trouble> {
    let Some(folder) = folder else {
        return Ok((Index::in_memory()?, None, Lives::InMemory));
    };
    let reason = if anew {
        RebuildReason::Damaged
    } else {
        match Index::open(&folder.current) {
            Opened::Ready(index) => return Ok((*index, None, Lives::OnDisk)),
            Opened::Rebuild(reason) => reason,
            // It is tried again: nobody knows whether anything is wrong with it.
            Opened::Unavailable(cause) => return Err(Broken::Unavailable(cause).into()),
        }
    };
    match make(&folder.current) {
        Ok(index) => Ok((index, Some(reason), Lives::OnDisk)),
        Err(trouble) => {
            let error = anyhow::Error::from(trouble);
            tracing::error!(
                ?error,
                "a search index cannot be stored, and lives in memory"
            );
            Ok((Index::in_memory()?, Some(reason), Lives::InMemory))
        }
    }
}

/// An empty index in an empty folder.
fn make(folder: &Path) -> Result<Index, Trouble> {
    IndexFolder::prepare(folder)?;
    Ok(Index::create(folder)?)
}

#[cfg(test)]
#[path = "keeper_tests.rs"]
mod tests;
