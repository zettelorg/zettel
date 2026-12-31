//! Tells the sockets of pages that somebody's access may have changed.
//!
//! Every commit is passed to the sockets that it can concern **before whoever made the change is told that it is
//! done**. From then on a socket is uncertain: nothing of the page goes out on it, and nothing comes in, until
//! somebody has looked what its visitor may do now. That is `looks.rs`, for all sockets of a workspace together.
//!
//! A socket is on the list before it is looked at who calls, and hears then what was committed since. So whatever
//! ends or lowers access comes before a look, or leads to another one.

mod looks;

pub(super) use looks::run;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::broadcast::error::TryRecvError;
use tokio::sync::{Notify, broadcast, watch};
use tokio::time::timeout;
use zettel_api::{AccessLevel, PageId, WorkspaceId};
use zettel_collab::CloseReason;
use zettel_db::{Committed, PagePlace, PageSet, Principal, Standing, WorkspaceSignal};

use super::memory::Payer;
use crate::auth::{CredentialEnd, credential_end, has_token, session_of};

pub(super) type Commits = broadcast::Receiver<Arc<Committed>>;

/// How long an announcement may take after the commit.
const A_MOMENT: Duration = Duration::from_millis(200);

/// What a socket has heard about its access.
#[derive(Debug, Clone, Copy)]
struct News {
    /// So many things happened that may have changed it. That it was put on the list is the first.
    changes: u64,
    /// So many of them had happened when it was looked up last.
    seen: u64,
    /// What the visitor may do, by that look.
    level: AccessLevel,
    /// So many looks in a row had no answer.
    failures: u32,
    /// Something was announced that nobody here knows.
    has_gap: bool,
    /// The session or token was not there.
    is_signed_out: bool,
    ended: Option<CloseReason>,
}

impl News {
    const FIRST: Self = Self {
        changes: 1,
        seen: 0,
        level: AccessLevel::View,
        failures: 0,
        has_gap: false,
        is_signed_out: false,
        ended: None,
    };

    fn is_certain(&self) -> bool {
        self.changes == self.seen && self.ended.is_none() && !self.is_signed_out
    }
}

/// Whose socket it is, and on which page.
#[derive(Debug, Clone)]
pub(super) struct Visitor {
    pub(super) caller: Principal,
    pub(super) workspace: WorkspaceId,
    pub(super) page: PageId,
}

/// One socket, as those see it who pass commits on, and who look.
#[derive(Debug)]
struct Watched {
    visitor: Visitor,
    news: watch::Sender<News>,
}

impl Watched {
    fn hear(&self, commit: &Committed) {
        match commit {
            Committed::Resync => self.miss(),
            Committed::Account(signals) => {
                let mut ends = signals.iter();
                let end = ends.find_map(|signal| credential_end(&self.visitor.caller, signal));
                if let Some(end) = end {
                    self.end(match end {
                        CredentialEnd::Renewed => CloseReason::Restarting,
                        CredentialEnd::Over => CloseReason::SignedOut,
                    });
                }
            }
            Committed::Workspace { id, signals } if *id == self.visitor.workspace => {
                signals.iter().for_each(|signal| self.hear_signal(signal));
            }
            Committed::Workspace { .. } => {}
        }
    }

    fn hear_signal(&self, signal: &WorkspaceSignal) {
        match signal {
            WorkspaceSignal::WorkspaceDeleted => self.end(CloseReason::Gone),
            WorkspaceSignal::TokenEnded(id) if has_token(&self.visitor.caller, *id) => {
                self.end(CloseReason::SignedOut);
            }
            // Whoever is named there: a name too few must let nobody read on.
            WorkspaceSignal::AccessChanged(_) => self.change(),
            WorkspaceSignal::Pages(set) if moves(set, self.visitor.page) => self.change(),
            WorkspaceSignal::Pages(_)
            | WorkspaceSignal::TokenEnded(_)
            | WorkspaceSignal::WorkspaceChanged
            | WorkspaceSignal::MembersChanged
            | WorkspaceSignal::SpacesChanged(_)
            | WorkspaceSignal::BodyProjected(_)
            | WorkspaceSignal::FavoritesChanged(_)
            | WorkspaceSignal::InboxChanged(_)
            | WorkspaceSignal::TagsChanged(_)
            | WorkspaceSignal::SearchedAnew(_)
            | WorkspaceSignal::SearchedLater(_)
            | WorkspaceSignal::Values { .. }
            | WorkspaceSignal::PropertiesChanged { .. } => {}
        }
    }

    fn change(&self) {
        self.news.send_modify(|news| news.changes += 1);
    }

    fn miss(&self) {
        self.news.send_modify(|news| {
            news.changes += 1;
            news.has_gap = true;
        });
    }

    fn is_certain(&self) -> bool {
        self.news.borrow().is_certain()
    }

    /// The access was looked up, with this many changes in it.
    fn looked(&self, changes: u64, standing: Standing) {
        if standing == Standing::NoPage {
            self.end(CloseReason::Forbidden);
        }
        self.news.send_modify(|news| {
            news.seen = news.seen.max(changes);
            news.failures = 0;
            match standing {
                Standing::SignedOut => news.is_signed_out = true,
                Standing::NoPage => {}
                Standing::May {
                    level,
                    place: PagePlace::Live,
                } => news.level = level,
                // There it can only be read.
                Standing::May {
                    level,
                    place: PagePlace::InTrash,
                } => news.level = level.min(AccessLevel::View),
            }
        });
    }

    fn has_no_answer(&self) {
        self.news.send_modify(|news| news.failures += 1);
    }

    /// The first reason stays.
    fn end(&self, why: CloseReason) {
        self.news.send_modify(|news| {
            news.ended.get_or_insert(why);
        });
    }
}

/// Whether this can change who may do what with a page: it goes to the trash or comes back, or gets another
/// access list. A page with a new title keeps its list.
fn moves(set: &PageSet, page: PageId) -> bool {
    let page_ids = match set {
        PageSet::Appeared { page_ids, .. } | PageSet::Disappeared { page_ids, .. } => page_ids,
        PageSet::Changed { before, after, .. } if before == after => return false,
        PageSet::Changed { page_ids, .. } => page_ids,
    };
    page_ids.contains(&page)
}

/// The sockets of one workspace.
#[derive(Debug, Default)]
struct Sockets {
    sockets: HashMap<u64, Arc<Watched>>,
    looks: looks::Looks,
}

/// Every socket of a page.
#[derive(Debug, Clone, Default)]
pub(super) struct Watchers {
    workspaces: Arc<Mutex<HashMap<WorkspaceId, Sockets>>>,
    /// Somebody has to be looked up.
    wake: Arc<Notify>,
}

impl Watchers {
    /// Nothing that holds the lock can leave the map half changed, so a panic does not spoil it.
    fn lock(&self) -> MutexGuard<'_, HashMap<WorkspaceId, Sockets>> {
        self.workspaces
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Puts a socket on the list. `since` was subscribed to before it was looked at who calls. `id` is no
    /// other socket's.
    pub(super) fn add(&self, id: u64, visitor: Visitor, mut since: Commits) -> Watch {
        let workspace = visitor.workspace;
        let watched = Arc::new(Watched {
            visitor,
            news: watch::Sender::new(News::FIRST),
        });
        let mut workspaces = self.lock();
        let theirs = workspaces.entry(workspace).or_default();
        theirs.sockets.insert(id, Arc::clone(&watched));
        drop(workspaces);
        // What comes from now on, it hears by itself. Hearing something twice does no harm.
        loop {
            match since.try_recv() {
                Ok(commit) => watched.hear(&commit),
                Err(TryRecvError::Lagged(_)) => watched.miss(),
                Err(TryRecvError::Empty | TryRecvError::Closed) => break,
            }
        }
        Watch {
            id,
            watched,
            watchers: self.clone(),
        }
    }

    /// How many sockets there are.
    #[cfg(test)]
    pub(super) fn count(&self) -> usize {
        self.lock()
            .values()
            .map(|theirs| theirs.sockets.len())
            .sum()
    }

    /// Passes a commit on. It takes next to no time.
    pub(super) fn hear(&self, commit: &Committed) {
        let mut workspaces = self.lock();
        let hear = |theirs: &mut Sockets| {
            let mut is_certain = true;
            for watched in theirs.sockets.values() {
                watched.hear(commit);
                is_certain &= watched.is_certain();
            }
            if !is_certain {
                theirs.looks.are_due();
            }
        };
        match commit {
            Committed::Workspace { id, .. } => workspaces.get_mut(id).into_iter().for_each(hear),
            Committed::Account(_) | Committed::Resync => workspaces.values_mut().for_each(hear),
        }
        drop(workspaces);
        self.wake.notify_one();
    }

    /// All places for sockets are taken. Closes one of the account that has most of them, in this workspace or else
    /// anywhere, if that is more than twice what the one who asks would have. `false`: nobody has that many.
    pub(super) fn cut_back(&self, payer: Payer) -> bool {
        let workspaces = self.lock();
        let of = |theirs: &Sockets| theirs.sockets.values().cloned().collect::<Vec<_>>();
        let here = workspaces.get(&payer.workspace).map(of).unwrap_or_default();
        let anywhere: Vec<_> = workspaces.values().flat_map(of).collect();
        drop(workspaces);
        close_one(&here, payer) || close_one(&anywhere, payer)
    }

    /// Has everybody in a workspace looked up of whom nobody knows what they may do.
    fn look(&self, workspace: WorkspaceId) {
        if let Some(theirs) = self.lock().get_mut(&workspace) {
            theirs.looks.are_due();
        }
        self.wake.notify_one();
    }
}

fn close_one(sockets: &[Arc<Watched>], payer: Payer) -> bool {
    let mut by_account = HashMap::<_, Vec<_>>::new();
    for watched in sockets {
        let theirs = by_account.entry(watched.visitor.caller.user_id());
        theirs.or_default().push(watched);
    }
    let mine = payer
        .account
        .and_then(|account| by_account.remove(&account));
    let at_least = 2 * (mine.map_or(0, |mine| mine.len()) + 1);
    let most = by_account.values().max_by_key(|theirs| theirs.len());
    let Some(most) = most.filter(|theirs| theirs.len() >= at_least) else {
        return false;
    };
    // One at a time: whoever is told to go already gives their place back in a moment.
    let is_going = |watched: &&&Arc<Watched>| watched.news.borrow().ended.is_some();
    if most.iter().find(is_going).is_none()
        && let Some(watched) = most.first()
    {
        watched.end(CloseReason::TooMuchOpen);
    }
    true
}

/// A socket on the list, until this is dropped.
#[derive(Debug)]
pub(super) struct Watch {
    id: u64,
    watched: Arc<Watched>,
    watchers: Watchers,
}

impl Watch {
    /// Ready when the credential or the workspace has ended, or the page cannot be read any more.
    pub(super) async fn ended(&self) -> CloseReason {
        let news = self.wait(|news| news.ended.is_some() || news.is_signed_out);
        let news = news.await;
        match news.ended {
            Some(why) => why,
            None => self.why_signed_out(news).await,
        }
    }

    /// Whether nothing has happened since the last look.
    pub(super) fn is_certain(&self) -> bool {
        self.watched.is_certain()
    }

    /// Waits until that is so. Whoever has lost their access waits for ever.
    pub(super) async fn certain(&self) {
        self.wait(News::is_certain).await;
    }

    /// Has it looked up now what somebody may do who is about to join. If the database does not answer, they come
    /// again when it does.
    pub(super) async fn look(&self) -> Result<(), CloseReason> {
        self.watched.news.send_modify(|news| {
            news.changes += 1;
            news.failures = 0;
        });
        self.watchers.look(self.watched.visitor.workspace);
        let news = self.wait(|news| news.is_certain() || news.failures > 0);
        if news.await.is_certain() {
            Ok(())
        } else {
            Err(CloseReason::Restarting)
        }
    }

    /// What the visitor may do, by the last look.
    pub(super) fn level(&self) -> AccessLevel {
        self.watched.news.borrow().level
    }

    /// Waits until that is something that is not `known`.
    pub(super) async fn level_changes(&self, is_known: impl Fn(AccessLevel) -> bool) {
        self.wait(|news| news.is_certain() && !is_known(news.level))
            .await;
    }

    async fn wait(&self, is_so: impl Fn(&News) -> bool) -> News {
        let mut news = self.watched.news.subscribe();
        loop {
            let now = *news.borrow_and_update();
            // An error would mean that the other end is gone, and it is in here.
            if is_so(&now) || news.changed().await.is_err() {
                return now;
            }
        }
    }

    /// A session that is not found has ended, or has another id since the password was changed. The
    /// announcement says which, and may come a moment later. If it was missed, the browser may as well
    /// connect again: whoever is signed out is refused then. An API token never gets another id.
    async fn why_signed_out(&self, news: News) -> CloseReason {
        if session_of(&self.watched.visitor.caller).is_none() {
            return CloseReason::SignedOut;
        }
        if news.has_gap {
            return CloseReason::Restarting;
        }
        let announced = timeout(A_MOMENT, self.wait(|news| news.ended.is_some())).await;
        let announced = announced.ok().and_then(|news| news.ended);
        announced.unwrap_or(CloseReason::SignedOut)
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let mut workspaces = self.watchers.lock();
        let workspace = self.watched.visitor.workspace;
        if let Some(theirs) = workspaces.get_mut(&workspace) {
            theirs.sockets.remove(&self.id);
            if theirs.sockets.is_empty() {
                workspaces.remove(&workspace);
            }
        }
    }
}

#[cfg(test)]
mod tests;
