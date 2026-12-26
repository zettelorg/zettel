//! What a committed write tells the rest of the server, so that open sockets can react.

use std::sync::Arc;

use tokio::sync::broadcast;
use zettel_api::{AccessListId, ApiTokenId, PageId, SessionId, UserId, WorkspaceId};

/// What one transaction changed. Ids only: whoever acts on it reads the rest with the rights of the
/// person it is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Committed {
    /// Sessions and accounts, whatever workspaces they are in.
    Account(Vec<AccountSignal>),
    /// Something in one workspace.
    Workspace {
        id: WorkspaceId,
        signals: Vec<WorkspaceSignal>,
    },
    /// The outcome of a commit is unknown: everyone loads everything again.
    Resync,
}

/// All of these end something, or put it in the place of something else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountSignal {
    SessionEnded(SessionId),
    /// The session goes on under another id, and with another cookie. What was opened with the old one
    /// may belong to somebody who had a copy, so it has to be opened again. This is no end: whoever is
    /// told that their session is over asks who is signed in, and the browser that changed the password
    /// may not have its new cookie yet.
    SessionRenewed {
        old: SessionId,
        new: SessionId,
    },
    /// Every session of the account ended, but for `except`.
    UserSessionsEnded {
        user_id: UserId,
        except: Option<SessionId>,
    },
    /// With the account's password, in whichever workspace the token was.
    TokenEnded(ApiTokenId),
    UserDisabled(UserId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkspaceSignal {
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
    /// Its owner revoked it.
    TokenEnded(ApiTokenId),
}

/// Pages that shared one access list before a change, and one after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageSet {
    /// New, or back from the trash.
    Appeared {
        after: AccessListId,
        page_ids: Vec<PageId>,
    },
    /// In the trash, or gone for good.
    Disappeared {
        before: AccessListId,
        page_ids: Vec<PageId>,
    },
    Changed {
        before: AccessListId,
        after: AccessListId,
        page_ids: Vec<PageId>,
    },
}

impl Committed {
    pub(crate) fn workspace_id(&self) -> Option<WorkspaceId> {
        match self {
            Self::Account(_) | Self::Resync => None,
            Self::Workspace { id, .. } => Some(*id),
        }
    }

    fn is_silent(&self) -> bool {
        match self {
            Self::Account(signals) => signals.is_empty(),
            Self::Workspace { signals, .. } => signals.is_empty(),
            Self::Resync => false,
        }
    }
}

/// How many commits a subscriber may fall behind before it misses some, and is told so.
const CAPACITY: usize = 1024;

/// Where commits are announced.
#[derive(Debug, Clone)]
pub(crate) struct Hub {
    sender: broadcast::Sender<Arc<Committed>>,
}

impl Hub {
    pub(crate) fn new() -> Self {
        Self {
            sender: broadcast::Sender::new(CAPACITY),
        }
    }

    pub(crate) fn subscribe(&self) -> broadcast::Receiver<Arc<Committed>> {
        self.sender.subscribe()
    }

    pub(crate) fn announce(&self, committed: Committed) {
        if !committed.is_silent() {
            // An error only means that nobody listens.
            let _ = self.sender.send(Arc::new(committed));
        }
    }
}
