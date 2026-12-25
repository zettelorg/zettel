//! What a committed write tells the rest of the server, so that open sockets can react.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::broadcast;
use zettel_api::{AccessListId, ApiTokenId, PageId, SessionId, UserId, WorkspaceId};

/// One thing that changed. Ids only: whoever acts on it reads the rest with the rights of the
/// person it is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signal {
    SessionEnded(SessionId),
    /// Every session of the account ended, but for `except`.
    UserSessionsEnded {
        user_id: UserId,
        except: Option<SessionId>,
    },
    TokenEnded(ApiTokenId),
    UserDisabled(UserId),
    WorkspaceChanged,
    WorkspaceDeleted,
    MembersChanged,
    /// Grants, lists, groups, roles or memberships changed: what somebody can read must be loaded
    /// again.
    AccessChanged,
    /// A space changed. Holds its default list, because only those who can read that before or
    /// after are told.
    SpacesChanged(AccessListId),
    Pages(PageSet),
    FavoritesChanged(UserId),
    /// The outcome of a commit is unknown: everyone loads everything again.
    Resync,
}

/// Pages that shared one access list before a change, and one after it. `None`: the page did not
/// exist, or no longer does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageSet {
    pub before: Option<AccessListId>,
    pub after: Option<AccessListId>,
    pub page_ids: Vec<PageId>,
}

/// Everything one transaction changed. `workspace_id` is `None` when it concerns accounts, or
/// everyone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Committed {
    pub workspace_id: Option<WorkspaceId>,
    pub signals: Vec<Signal>,
}

/// How many commits a subscriber may fall behind before it misses some, and is told so.
const CAPACITY: usize = 1024;

/// Where commits are announced.
#[derive(Debug, Clone)]
pub(crate) struct Hub {
    sender: broadcast::Sender<Arc<Committed>>,
    turns: Arc<Mutex<Turns>>,
}

/// One lock per workspace, held from `COMMIT` until it is announced. A second writer cannot commit
/// before the first has, because of the lock on the workspace's row, but without this it could be
/// announced first.
type Turns = HashMap<WorkspaceId, Arc<tokio::sync::Mutex<()>>>;

/// The turn of one commit; ends when it is dropped. Commits that belong to no workspace need
/// none: what they announce only ends things, so their order does not matter.
pub(crate) type Turn = Option<tokio::sync::OwnedMutexGuard<()>>;

impl Hub {
    pub(crate) fn new() -> Self {
        Self {
            sender: broadcast::Sender::new(CAPACITY),
            turns: Arc::default(),
        }
    }

    pub(crate) fn subscribe(&self) -> broadcast::Receiver<Arc<Committed>> {
        self.sender.subscribe()
    }

    pub(crate) fn announce(&self, committed: Committed) {
        if !committed.signals.is_empty() {
            // An error only means that nobody listens.
            let _ = self.sender.send(Arc::new(committed));
        }
    }

    /// Tells everyone to load everything again.
    pub(crate) fn resync(&self) {
        self.announce(Committed {
            workspace_id: None,
            signals: vec![Signal::Resync],
        });
    }

    pub(crate) async fn turn(&self, workspace: Option<WorkspaceId>) -> Turn {
        let lock = {
            let mut turns = self.turns.lock().unwrap_or_else(PoisonError::into_inner);
            Arc::clone(turns.entry(workspace?).or_default())
        };
        Some(lock.lock_owned().await)
    }
}
