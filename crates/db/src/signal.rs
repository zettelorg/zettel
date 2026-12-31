//! What a committed write tells the rest of the server, so that open sockets can react.

use std::fmt;
use std::sync::{Arc, PoisonError, RwLock};

use tokio::sync::broadcast;
use zettel_api::{AccessListId, ApiTokenId, PageId, SessionId, UserId, WorkspaceId};
use zettel_collab::Through;

use crate::search::Moves;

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

/// Who has asked for a change, and may look at once for what they have changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AskedBy {
    Somebody(Author),
    /// Nobody waits for it. The server did it by itself, if only in the name of somebody, as an import does.
    Nobody,
}

/// Whoever changes something or looks for something: an account, and what it does that with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Author {
    pub(crate) account: UserId,
    pub(crate) with: Means,
}

/// What an account does something with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Means {
    Browser,
    /// A program, whichever way it came in.
    Token(ApiTokenId),
    /// The assistant of the server. It changes nothing.
    Assistant,
}

impl Author {
    pub(crate) fn at_browser(account: UserId) -> Self {
        Self {
            account,
            with: Means::Browser,
        }
    }

    /// Whoever has written a row of the log of a page.
    pub(crate) fn of_edit(account: UserId, through: Option<Through>) -> Self {
        let with = through.map_or(Means::Browser, |it| Means::Token(it.token));
        Self { account, with }
    }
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
    /// Grants, lists, groups, roles or memberships changed, so what these readers can open may have. A
    /// commit that touches several kinds has one signal for each.
    ///
    /// Every open socket loads its access again, whoever is named here, so a name too few lets nobody
    /// read on. It only decides who is told of a change that was undone again before they could look:
    /// a name too many shows them that something happened which does not concern them.
    AccessChanged(Readers),
    /// A space changed. Holds its default list, because only those who can read that before or
    /// after are told.
    SpacesChanged(AccessListId),
    Pages(PageSet),
    /// The stored content of a page has changed, for whoever makes something from it. Browsers hear of it
    /// as `Pages`, and less often: with 200 pages being typed in, this comes many times a second.
    BodyProjected(PageId),
    FavoritesChanged(UserId),
    /// What these people were told in the workspace is different. Each of them can read the page that it is
    /// about, and nobody else hears of it. It says no page: where something happened is not for a signal.
    InboxChanged(Vec<UserId>),
    /// A tag was made, changed or deleted. Holds the lists of the pages that it is on, or was: whoever does not
    /// know all tags is told only if they can read one of them. The pages are in `Pages` only if somebody puts
    /// a tag on them or takes it off, not if the tag is deleted: there may be a hundred thousand.
    TagsChanged(Vec<AccessListId>),
    /// Search has to read these pages again, and nobody else hears of it: something that is found by them has another
    /// name, such as a tag, and is told of by itself. There may be a hundred thousand.
    SearchedAnew(Vec<PageId>),
    /// Search will have to read these pages again, and that is stored: [`Self::SearchedAnew`] follows. It is for whoever has
    /// asked for the change alone, whose next search lacks it until then.
    SearchedLater(Vec<PageId>),
    /// What these pages have of their properties changed, and nothing else about them. They are on this list,
    /// which a value never changes. Browsers hear of it apart from `Pages`, so that a ticked box makes nobody
    /// fetch the node of its page.
    Values {
        list: AccessListId,
        page_ids: Vec<PageId>,
    },
    /// A property or one of its options was made, changed or deleted, or a column or a view of a database.
    /// Holds the lists of whatever shows it: the pages that have a value of it and, for what belongs to a
    /// database, the database. Of a view, which only the database shows, that one list alone.
    PropertiesChanged {
        known: KnownTo,
        lists: Vec<AccessListId>,
        /// The databases that show it, each with its list: only its readers are told which one it is.
        databases: Vec<(PageId, AccessListId)>,
    },
    /// Its owner revoked it.
    TokenEnded(ApiTokenId),
}

impl WorkspaceSignal {
    /// The pages of which it will have something else once the server has gone through them.
    #[must_use]
    pub fn in_search_later(&self) -> &[PageId] {
        if let Self::SearchedLater(pages) = self {
            pages
        } else {
            &[]
        }
    }

    /// The pages of which a search index has something else now.
    #[must_use]
    pub fn in_search(&self) -> &[PageId] {
        match self {
            Self::BodyProjected(page) => std::slice::from_ref(page),
            Self::SearchedAnew(page_ids) => page_ids,
            Self::Pages(
                PageSet::Appeared { page_ids, .. }
                | PageSet::Disappeared { page_ids, .. }
                | PageSet::Changed { page_ids, .. },
            )
            // A changed value is an edit of its page, by whose date pages are found.
            | Self::Values { page_ids, .. } => page_ids,
            // What concerns a page is in `Pages` as well.
            Self::WorkspaceChanged
            | Self::WorkspaceDeleted
            | Self::MembersChanged
            | Self::AccessChanged(_)
            | Self::SpacesChanged(_)
            | Self::FavoritesChanged(_)
            | Self::InboxChanged(_)
            | Self::TagsChanged(_)
            | Self::SearchedLater(_)
            | Self::PropertiesChanged { .. }
            | Self::TokenEnded(_) => &[],
        }
    }
}

/// Who knows of a property without reading a page that shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KnownTo {
    /// It is one of the workspace: every member who is no guest knows what it is called.
    Members,
    /// It belongs to a database: nobody but whoever reads one of the lists.
    Readers,
}

impl KnownTo {
    /// Whether somebody knows of it who reads no page that shows it. `is_member` says that they are a member
    /// and no guest, and no program that is held to one space.
    #[must_use]
    pub fn includes(self, is_member: bool) -> bool {
        match self {
            Self::Members => is_member,
            Self::Readers => false,
        }
    }
}

/// Whoever may be able to open more or less than before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Readers {
    /// These people: their role or groups changed, or they were put on a list, taken off one, or given
    /// another level there. For a group, those who are in it: `access::readers_of` finds them.
    People(Vec<UserId>),
    /// What "everyone" on a list means: all members but the guests.
    Everyone,
    /// Whoever could read one of these lists, or can now. For a list that is deleted or stands somewhere
    /// else in the tree: that list, or the ones above it before and after. Not enough for somebody who is
    /// put on a list or taken off it, who may read it neither before nor after a few such changes.
    Of(Vec<AccessListId>),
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
    pub(crate) moves: Moves,
    listeners: Arc<RwLock<Vec<Listener>>>,
}

/// Somebody who hears of a commit before anybody else does.
struct Listener(Box<dyn Fn(&Committed) + Send + Sync>);

impl fmt::Debug for Listener {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Listener(..)")
    }
}

impl Hub {
    pub(crate) fn new() -> Self {
        Self {
            sender: broadcast::Sender::new(CAPACITY),
            moves: Moves::default(),
            listeners: Arc::default(),
        }
    }

    pub(crate) fn subscribe(&self) -> broadcast::Receiver<Arc<Committed>> {
        self.sender.subscribe()
    }

    pub(crate) fn listen(&self, listen: impl Fn(&Committed) + Send + Sync + 'static) {
        let mut listeners = self
            .listeners
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        listeners.push(Listener(Box::new(listen)));
    }

    /// To be called before whoever made the change hears that it is done. Those who listen are not told who that is.
    pub(crate) fn announce(&self, committed: Committed, asked_by: AskedBy) {
        if committed.is_silent() {
            return;
        }
        // First of all: whoever reads a page again because of this must find it noted.
        self.moves.note(&committed, asked_by);
        let committed = Arc::new(committed);
        // In this order: whoever begins to listen in between has it from the one or from the other. An error
        // only means that nobody has subscribed.
        let _ = self.sender.send(Arc::clone(&committed));
        let listeners = self
            .listeners
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        listeners
            .iter()
            .for_each(|Listener(listen)| listen(&committed));
    }
}
