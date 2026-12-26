//! Tells the sockets of pages that somebody's access may have changed.
//!
//! One task hears every commit and passes it to the sockets that it can concern. A socket is on the list
//! before it is looked at who calls, and hears then what was committed since. So whatever ends or lowers
//! access comes after a look that the socket makes, or leads to another one.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::broadcast::error::{RecvError, TryRecvError};
use tokio::sync::{Notify, broadcast, watch};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use zettel_api::{PageId, WorkspaceId};
use zettel_collab::CloseReason;
use zettel_db::{Committed, PageSet, Principal, WorkspaceSignal};

use super::Rooms;
use crate::auth::{CredentialEnd, credential_end, has_token, session_of};

pub(super) type Commits = broadcast::Receiver<Arc<Committed>>;

/// How long an announcement may take after the commit.
const A_MOMENT: Duration = Duration::from_millis(200);

/// What a socket has heard about its access.
#[derive(Debug, Clone, Copy, Default)]
struct News {
    /// So many things happened that may have changed it.
    changes: u64,
    /// So many of them had happened when it was looked up last.
    seen: u64,
    /// Something was announced that nobody here knows.
    has_gap: bool,
    ended: Option<CloseReason>,
}

/// Whose socket it is, and on which page.
#[derive(Debug, Clone)]
pub(super) struct Visitor {
    pub(super) caller: Principal,
    pub(super) workspace: WorkspaceId,
    pub(super) page: PageId,
}

/// One socket, as the task sees it.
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
            | WorkspaceSignal::TagsChanged(_) => {}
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

type Sockets = HashMap<WorkspaceId, HashMap<u64, Arc<Watched>>>;

/// Every socket of a page.
#[derive(Debug, Clone, Default)]
pub(super) struct Watchers {
    sockets: Arc<Mutex<Sockets>>,
}

impl Watchers {
    /// Nothing that holds the lock can leave the map half changed, so a panic does not spoil it.
    fn lock(&self) -> MutexGuard<'_, Sockets> {
        self.sockets.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Puts a socket on the list. `since` was subscribed to before it was looked at who calls. `id` is no
    /// other socket's.
    pub(super) fn add(&self, id: u64, visitor: Visitor, mut since: Commits) -> Watch {
        let workspace = visitor.workspace;
        let watched = Arc::new(Watched {
            visitor,
            news: watch::Sender::default(),
        });
        let mut sockets = self.lock();
        let theirs = sockets.entry(workspace).or_default();
        theirs.insert(id, Arc::clone(&watched));
        drop(sockets);
        // What comes from now on, the task passes on. Hearing something twice does no harm.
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
            hurry: Notify::new(),
        }
    }

    pub(super) fn hear(&self, commit: &Committed) {
        let sockets = self.lock();
        match commit {
            Committed::Workspace { id, .. } => {
                let theirs = sockets.get(id).into_iter().flat_map(HashMap::values);
                theirs.for_each(|watched| watched.hear(commit));
            }
            Committed::Account(_) | Committed::Resync => {
                let all = sockets.values().flat_map(HashMap::values);
                all.for_each(|watched| watched.hear(commit));
            }
        }
    }
}

/// Passes on what is committed, until `stop`.
pub(super) async fn run(rooms: Arc<Rooms>, mut commits: Commits, stop: CancellationToken) {
    let work = async {
        loop {
            match commits.recv().await {
                Ok(commit) => rooms.watchers.hear(&commit),
                Err(RecvError::Lagged(_)) => rooms.watchers.hear(&Committed::Resync),
                Err(RecvError::Closed) => return,
            }
        }
    };
    // Either way there is nothing more to hear.
    let _ = stop.run_until_cancelled(work).await;
}

/// A socket on the list, until this is dropped.
#[derive(Debug)]
pub(super) struct Watch {
    id: u64,
    watched: Arc<Watched>,
    watchers: Watchers,
    hurry: Notify,
}

impl Watch {
    pub(super) fn visitor(&self) -> &Visitor {
        &self.watched.visitor
    }

    /// Ready when the credential, or the workspace, has ended.
    pub(super) async fn ended(&self) -> CloseReason {
        let mut news = self.watched.news.subscribe();
        loop {
            if let Some(why) = news.borrow_and_update().ended {
                return why;
            }
            // The other end is in here.
            if news.changed().await.is_err() {
                return CloseReason::Restarting;
            }
        }
    }

    /// Whether nothing has happened since the last look.
    pub(super) fn is_certain(&self) -> bool {
        let news = self.watched.news.borrow();
        news.changes == news.seen && news.ended.is_none()
    }

    /// Waits until that is so, and asks for a look.
    pub(super) async fn certain(&self) {
        self.hurry.notify_one();
        self.wait(|news| news.changes == news.seen && news.ended.is_none())
            .await;
    }

    /// Ready when there is a reason to look.
    pub(super) async fn uncertain(&self) {
        self.wait(|news| news.changes != news.seen).await;
    }

    /// Ready when somebody waits for a look.
    pub(super) async fn hurried(&self) {
        self.hurry.notified().await;
    }

    async fn wait(&self, is_so: impl Fn(&News) -> bool) {
        let mut news = self.watched.news.subscribe();
        // An error would mean that the other end is gone, and it is in here.
        let _ = news.wait_for(|news| is_so(news)).await;
    }

    /// To be taken before a look, and given back after it.
    pub(super) fn changes(&self) -> u64 {
        self.watched.news.borrow().changes
    }

    /// The access was looked up, with all of these changes in it.
    pub(super) fn looked(&self, changes: u64) {
        self.watched
            .news
            .send_modify(|news| news.seen = news.seen.max(changes));
    }

    /// A session that is not found has ended, or has another id since the password was changed. The
    /// announcement says which, and may come a moment later. If it was missed, the browser may as well
    /// connect again: whoever is signed out is refused then. An API token never gets another id.
    pub(super) async fn why_signed_out(&self) -> CloseReason {
        if session_of(&self.visitor().caller).is_none() {
            return CloseReason::SignedOut;
        }
        if self.watched.news.borrow().has_gap {
            return CloseReason::Restarting;
        }
        let announced = timeout(A_MOMENT, self.ended()).await;
        announced.unwrap_or(CloseReason::SignedOut)
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let mut sockets = self.watchers.lock();
        let workspace = self.watched.visitor.workspace;
        if let Some(theirs) = sockets.get_mut(&workspace) {
            theirs.remove(&self.id);
            if theirs.is_empty() {
                sockets.remove(&workspace);
            }
        }
    }
}

#[cfg(test)]
#[path = "watch_tests.rs"]
mod tests;
