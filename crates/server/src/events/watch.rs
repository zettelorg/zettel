//! Follows the commits of a workspace for one client: loads what the caller may read, and loads it again
//! when access changes. What to say about them is decided in `feed.rs`.
//!
//! What was loaded may be newer than the commits that were heard: those that land while the database
//! answers are announced later. So after loading, everything is heard that was announced meanwhile, and
//! if access changed again, it is loaded again.

use std::convert::Infallible;
use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::broadcast::error::{RecvError, TryRecvError};
use tokio::sync::{Semaphore, broadcast, mpsc};
use tokio::time::{Instant, MissedTickBehavior, interval_at, timeout};
use zettel_api::WorkspaceEvent;
use zettel_db::{Committed, Db, DbError};

use super::feed::{Access, Backlog, Listener, tell};
use super::goodbye::Goodbye;

/// How often access may change while it is being loaded, before everything is started anew, and how often
/// that is done.
const TRIES: usize = 5;

/// How long an announcement may take after the commit.
const A_MOMENT: Duration = Duration::from_millis(200);

/// One client's view of its workspace.
#[derive(Debug)]
pub(super) struct Watcher {
    pub(super) db: Db,
    pub(super) listener: Listener,
    pub(super) commits: broadcast::Receiver<Arc<Committed>>,
    /// How many clients may ask the database at once, shared by all: one change of access makes every
    /// client of a workspace ask, and requests need connections as well.
    pub(super) loads: Arc<Semaphore>,
}

impl Watcher {
    /// Says what changes, until there is a reason to stop. `check` is how often to look whether the
    /// session or API token has expired, which nobody announces.
    ///
    /// It never waits for the client: when there is no room in `client`, that one is too slow.
    pub(super) async fn run(
        mut self,
        client: mpsc::Sender<WorkspaceEvent>,
        check: Duration,
    ) -> Goodbye {
        match self.follow(&client, check).await {
            Err(goodbye) => goodbye,
        }
    }

    async fn follow(
        &mut self,
        client: &mpsc::Sender<WorkspaceEvent>,
        check: Duration,
    ) -> Result<Infallible, Goodbye> {
        let mut access = self.start().await?;
        say(client, WorkspaceEvent::Ready)?;
        let mut checks = interval_at(Instant::now() + check, check);
        checks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            let mut backlog = Backlog::default();
            tokio::select! {
                heard = self.commits.recv() => hear(&self.listener, &mut backlog, heard)?,
                _ = checks.tick() => {
                    let caller = self.db.revalidate(&self.listener.caller).await;
                    if caller.map_err(failed)?.is_none() {
                        return Err(self.why_signed_out(&mut backlog).await);
                    }
                    continue;
                }
            }
            for event in self.catch_up(&mut access, backlog).await? {
                say(client, event)?;
            }
        }
    }

    /// Looks everything up, after subscribing. What was checked before the upgrade does not count: what
    /// ended between that check and the subscription was announced to nobody here.
    ///
    /// Commits that arrive meanwhile are in what the client loads next. But once access changes, nobody
    /// can tell whether that is in what was loaded, so it begins again.
    async fn start(&mut self) -> Result<Access, Goodbye> {
        for _ in 0..TRIES {
            self.commits = self.commits.resubscribe();
            let mut backlog = Backlog::default();
            let access = self.load(&mut backlog).await?;
            if backlog.is_loaded() && !backlog.has_missed_some() {
                return Ok(access);
            }
        }
        Err(Goodbye::TooSlow)
    }

    /// What to tell the client about `backlog` and whatever else has been announced by now.
    async fn catch_up(
        &mut self,
        access: &mut Access,
        mut backlog: Backlog,
    ) -> Result<Vec<WorkspaceEvent>, Goodbye> {
        self.hear_the_rest(&mut backlog)?;
        let mut reloaded = None;
        for _ in 0..TRIES {
            if backlog.has_missed_some() {
                break;
            }
            if backlog.is_loaded() {
                let events = tell(access, reloaded.as_ref(), &backlog);
                if let Some(reloaded) = reloaded {
                    *access = reloaded;
                }
                return Ok(events);
            }
            reloaded = Some(self.load(&mut backlog).await?);
        }
        *access = self.start().await?;
        Ok(vec![WorkspaceEvent::Resync])
    }

    /// Who the caller is and what they can read, as of every commit in `backlog` before this call or
    /// later. Goes on listening, so whatever ends the socket does so at once.
    async fn load(&mut self, backlog: &mut Backlog) -> Result<Access, Goodbye> {
        let turn = Arc::clone(&self.loads).acquire_owned();
        // Nobody closes the semaphore.
        let _turn = self.listening(backlog, turn).await?;
        self.hear_the_rest(backlog)?;
        backlog.is_loading();
        let load = check_in(self.db.clone(), self.listener.clone());
        let access = match self.listening(backlog, load).await? {
            Err(Goodbye::SignedOut) => return Err(self.why_signed_out(backlog).await),
            loaded => loaded?,
        };
        self.hear_the_rest(backlog)?;
        Ok(access)
    }

    /// A session that is not found has ended, or has another id since the password was changed. The
    /// announcement says which, and may come a moment later.
    async fn why_signed_out(&mut self, backlog: &mut Backlog) -> Goodbye {
        let forever = std::future::pending::<Infallible>();
        match timeout(A_MOMENT, self.listening(backlog, forever)).await {
            Ok(Err(goodbye)) => goodbye,
            Err(_elapsed) => Goodbye::SignedOut,
        }
    }

    async fn listening<T>(
        &mut self,
        backlog: &mut Backlog,
        work: impl Future<Output = T>,
    ) -> Result<T, Goodbye> {
        let mut work = pin!(work);
        loop {
            tokio::select! {
                done = &mut work => return Ok(done),
                heard = self.commits.recv() => hear(&self.listener, backlog, heard)?,
            }
        }
    }

    /// Hears everything that has been announced.
    fn hear_the_rest(&mut self, backlog: &mut Backlog) -> Result<(), Goodbye> {
        loop {
            let heard = match self.commits.try_recv() {
                Ok(commit) => Ok(commit),
                Err(TryRecvError::Empty) => return Ok(()),
                Err(TryRecvError::Lagged(count)) => Err(RecvError::Lagged(count)),
                Err(TryRecvError::Closed) => Err(RecvError::Closed),
            };
            hear(&self.listener, backlog, heard)?;
        }
    }
}

fn hear(
    listener: &Listener,
    backlog: &mut Backlog,
    heard: Result<Arc<Committed>, RecvError>,
) -> Result<(), Goodbye> {
    match heard {
        Ok(commit) => listener.hear(backlog, commit),
        Err(RecvError::Lagged(_)) => {
            backlog.miss();
            Ok(())
        }
        // The database handle is gone, and with it the server.
        Err(RecvError::Closed) => Err(Goodbye::ShuttingDown),
    }
}

/// Looks the session or API token up again, then the membership, then the lists.
async fn check_in(db: Db, listener: Listener) -> Result<Access, Goodbye> {
    let caller = db.revalidate(&listener.caller).await.map_err(failed)?;
    let caller = caller.ok_or(Goodbye::SignedOut)?;
    let scope = db.enter(&caller, listener.workspace).await;
    let scope = scope.map_err(failed)?;
    let lists = db.readable_lists(&scope).await.map_err(failed)?;
    Ok(Access { scope, lists })
}

/// The one refusal here is that the caller is not in the workspace.
fn failed(error: DbError) -> Goodbye {
    match error {
        DbError::Refused(_) => Goodbye::Removed,
        DbError::Constraint { .. } | DbError::Unavailable(_) | DbError::Internal(_) => {
            tracing::warn!(error = ?anyhow::Error::from(error), "an event socket ends");
            Goodbye::Failed
        }
    }
}

fn say(client: &mpsc::Sender<WorkspaceEvent>, event: WorkspaceEvent) -> Result<(), Goodbye> {
    client.try_send(event).map_err(|error| match error {
        mpsc::error::TrySendError::Full(_) => Goodbye::TooSlow,
        mpsc::error::TrySendError::Closed(_) => Goodbye::Gone,
    })
}
