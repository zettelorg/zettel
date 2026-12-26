//! What a client is told about the commits that its socket hears of. No input and output here: see
//! `watch.rs`.
//!
//! A client must never get the id of a page that its reader could see at no time. What they can read is
//! known at two moments only: when their lists were loaded last, and when they are loaded again after a
//! change of access. Several commits may lie between, and a page may have been on other lists meanwhile.
//! So whatever was heard since the last time is looked at together, as a [`Backlog`]: where a page was at
//! its beginning and where it is at its end is certain, and only that gives the page a name. For anything
//! that might have been readable in between, the client is told to fetch the tree, without a name.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::sync::Arc;

use zettel_api::{
    AccessListId, ApiTokenId, PageId, SessionId, WorkspaceEvent, WorkspaceId, WorkspaceRole,
};
use zettel_db::{
    AccountSignal, Committed, Credential, PageIds, PageSet, Principal, ReadableLists, Readers,
    Scope, WorkspaceSignal,
};

use super::goodbye::Goodbye;

/// What the caller is and what they can read, at one moment.
#[derive(Debug, Clone)]
pub(super) struct Access {
    pub(super) scope: Scope,
    pub(super) lists: ReadableLists,
}

impl Access {
    fn reads(&self, list: AccessListId) -> bool {
        self.lists.level(list).is_some()
    }

    fn is_among(&self, readers: &Readers) -> bool {
        match readers {
            Readers::People(people) => people.contains(&self.scope.user_id()),
            Readers::Everyone => self.scope.shown_role() > WorkspaceRole::Guest,
            Readers::Of(lists) => lists.iter().any(|list| self.reads(*list)),
        }
    }

    /// A program for one space is not told what its maker is in the workspace.
    fn is_the_same_as(&self, other: &Self) -> bool {
        let has_the_same_role = self.scope.shown_role() == other.scope.shown_role();
        self.lists == other.lists && (has_the_same_role || self.scope.is_confined())
    }
}

/// Commits about the workspace that the client has not been told of, in their order.
#[derive(Debug, Default)]
pub(super) struct Backlog {
    commits: Vec<Arc<Committed>>,
    /// How many of them changed who can read what.
    access_changes: usize,
    /// How many of those were there already when the caller's access was loaded last.
    loaded: usize,
    missed_some: bool,
    /// Whether something was missed before this one began.
    comes_after_a_gap: bool,
}

impl Backlog {
    /// An empty one. `comes_after_a_gap`: something was missed before.
    pub(super) fn new(comes_after_a_gap: bool) -> Self {
        Self {
            comes_after_a_gap,
            ..Self::default()
        }
    }

    /// Whether what is missing here may have been announced, and missed.
    pub(super) fn has_a_gap(&self) -> bool {
        self.missed_some || self.comes_after_a_gap
    }

    /// Something was announced that nobody knows here.
    pub(super) fn miss(&mut self) {
        self.missed_some = true;
    }

    pub(super) fn has_missed_some(&self) -> bool {
        self.missed_some
    }

    /// The caller's access is loaded after this, and so with everything that is in here.
    pub(super) fn is_loading(&mut self) {
        self.loaded = self.access_changes;
    }

    /// Whether what the caller can read is known as of the last commit.
    pub(super) fn is_loaded(&self) -> bool {
        self.loaded == self.access_changes
    }
}

/// Whose socket it is, and where.
#[derive(Debug, Clone)]
pub(super) struct Listener {
    pub(super) caller: Principal,
    pub(super) workspace: WorkspaceId,
}

impl Listener {
    /// Puts a commit in the backlog, unless it is about something else. Fails if it ends the socket.
    pub(super) fn hear(
        &self,
        backlog: &mut Backlog,
        commit: Arc<Committed>,
    ) -> Result<(), Goodbye> {
        let signals = match &*commit {
            Committed::Resync => {
                backlog.miss();
                return Ok(());
            }
            Committed::Account(signals) => {
                let goodbye = signals.iter().find_map(|signal| self.goodbye(signal));
                return goodbye.map_or(Ok(()), Err);
            }
            Committed::Workspace { id, .. } if *id != self.workspace => return Ok(()),
            Committed::Workspace { signals, .. } => signals,
        };
        let mut changes_access = false;
        for signal in signals {
            match signal {
                WorkspaceSignal::WorkspaceDeleted => return Err(Goodbye::WorkspaceDeleted),
                WorkspaceSignal::TokenEnded(id) if self.has_token(*id) => {
                    return Err(Goodbye::SignedOut);
                }
                WorkspaceSignal::AccessChanged(_) => changes_access = true,
                WorkspaceSignal::TokenEnded(_)
                | WorkspaceSignal::WorkspaceChanged
                | WorkspaceSignal::MembersChanged
                | WorkspaceSignal::SpacesChanged(_)
                | WorkspaceSignal::Pages(_)
                | WorkspaceSignal::BodyProjected(_)
                | WorkspaceSignal::FavoritesChanged(_)
                | WorkspaceSignal::TagsChanged(_) => {}
            }
        }
        backlog.access_changes += usize::from(changes_access);
        backlog.commits.push(commit);
        Ok(())
    }

    /// Why the socket ends with this signal, if it does.
    fn goodbye(&self, signal: &AccountSignal) -> Option<Goodbye> {
        let session = self.session();
        let is_over = match signal {
            AccountSignal::SessionRenewed { old, .. } => {
                return (session == Some(*old)).then_some(Goodbye::Renewed);
            }
            AccountSignal::SessionEnded(id) => session == Some(*id),
            AccountSignal::UserSessionsEnded { user_id, except } => {
                *user_id == self.caller.user_id() && session.is_some() && session != *except
            }
            AccountSignal::TokenEnded(id) => self.has_token(*id),
            AccountSignal::UserDisabled(user) => *user == self.caller.user_id(),
        };
        is_over.then_some(Goodbye::SignedOut)
    }

    fn session(&self) -> Option<SessionId> {
        match self.caller.credential() {
            Credential::Session { id, .. } => Some(*id),
            Credential::Token { .. } => None,
        }
    }

    pub(super) fn is_program(&self) -> bool {
        self.session().is_none()
    }

    fn has_token(&self, token: ApiTokenId) -> bool {
        match self.caller.credential() {
            Credential::Session { .. } => false,
            Credential::Token { id, .. } => *id == token,
        }
    }
}

/// What to tell the client about `backlog`. `before` is the caller's access as the client knows it, and
/// `reloaded` what was loaded after the last change of access in there, if there is one.
pub(super) fn tell(
    before: &Access,
    reloaded: Option<&Access>,
    backlog: &Backlog,
) -> Vec<WorkspaceEvent> {
    let after = reloaded.unwrap_or(before);
    let mut pages = Pages {
        before,
        reloaded,
        count: 0,
        fates: BTreeMap::new(),
        is_uncertain: false,
    };
    let mut others = Others::default();
    let mut is_touched = false;
    // A program for one space hears of pages and spaces that it can read, and nothing else.
    let is_confined = after.scope.is_confined();
    let signals = backlog.commits.iter().filter_map(|commit| match &**commit {
        Committed::Workspace { signals, .. } => Some(signals),
        Committed::Account(_) | Committed::Resync => None,
    });
    for signal in signals.flatten() {
        match signal {
            WorkspaceSignal::Pages(set) => pages.add(set),
            WorkspaceSignal::SpacesChanged(list) => {
                others.spaces |= before.reads(*list) || after.reads(*list);
            }
            WorkspaceSignal::MembersChanged => {
                let is_guest = after.scope.require(WorkspaceRole::Member).is_err();
                others.members |= !is_guest && !is_confined;
            }
            WorkspaceSignal::WorkspaceChanged => others.workspace |= !is_confined,
            WorkspaceSignal::FavoritesChanged(user) => {
                others.favorites |= *user == before.scope.user_id() && !is_confined;
            }
            WorkspaceSignal::TagsChanged(lists) => {
                let is_guest = after.scope.require(WorkspaceRole::Member).is_err();
                let mut lists = lists.iter();
                others.tags |= (!is_guest && !is_confined)
                    || lists.any(|list| before.reads(*list) || after.reads(*list));
            }
            // `hear` has seen to these.
            WorkspaceSignal::WorkspaceDeleted | WorkspaceSignal::TokenEnded(_) => {}
            // Not for browsers: they hear of the page itself.
            WorkspaceSignal::BodyProjected(_) => {}
            WorkspaceSignal::AccessChanged(readers) => {
                is_touched |= before.is_among(readers) || after.is_among(readers);
            }
        }
    }
    // After two changes, the client may hold what the caller could read only between them. Whoever none
    // of them touches could read the same all along, and is not told that others share something.
    let may_be_stale = is_touched && backlog.access_changes > 1;
    others.access = !after.is_the_same_as(before) || may_be_stale;
    let mut events = pages.events();
    if others.access {
        // The client fetches the tree anyway. This would only tell that there were many pages, which may
        // have been gone before the reader could see the list they were on.
        events.retain(|event| *event != WorkspaceEvent::TreeChanged);
    }
    events.extend(others.events());
    events
}

/// Changes that an event names without details.
#[derive(Debug, Default)]
struct Others {
    access: bool,
    spaces: bool,
    members: bool,
    workspace: bool,
    favorites: bool,
    tags: bool,
}

impl Others {
    fn events(&self) -> impl Iterator<Item = WorkspaceEvent> {
        [
            (self.access, WorkspaceEvent::AccessChanged),
            (self.spaces, WorkspaceEvent::SpacesChanged),
            (self.members, WorkspaceEvent::MembersChanged),
            (self.workspace, WorkspaceEvent::WorkspaceChanged),
            (self.favorites, WorkspaceEvent::FavoritesChanged),
            (self.tags, WorkspaceEvent::TagsChanged),
        ]
        .into_iter()
        .filter_map(|(has_changed, event)| has_changed.then_some(event))
    }
}

/// Changed pages that the reader may have seen, or can see.
struct Pages<'a> {
    before: &'a Access,
    reloaded: Option<&'a Access>,
    count: usize,
    fates: BTreeMap<PageId, Fate>,
    /// Whether the reader might have seen one that must not be named.
    is_uncertain: bool,
}

/// What became of one page.
#[derive(Debug, Clone, Copy)]
struct Fate {
    /// Whether the reader could certainly see it at some time.
    was_seen: bool,
    /// The list it is on now; `None` in the trash.
    list: Option<AccessListId>,
}

impl Pages<'_> {
    fn add(&mut self, set: &PageSet) {
        let (before, after, page_ids) = match set {
            PageSet::Appeared { after, page_ids } => (None, Some(*after), page_ids),
            PageSet::Disappeared { before, page_ids } => (Some(*before), None, page_ids),
            PageSet::Changed {
                before,
                after,
                page_ids,
            } => (Some(*before), Some(*after), page_ids),
        };
        if !self.may_read(before) && !self.may_read(after) {
            return;
        }
        self.count += page_ids.len();
        if self.count > PageIds::MAX {
            return;
        }
        for page in page_ids {
            self.follow(*page, before, after);
        }
    }

    /// Whether the reader could see the pages of a list at some time, as far as anybody knows.
    fn may_read(&self, list: Option<AccessListId>) -> bool {
        list.is_some_and(|list| {
            self.before.reads(list) || self.reloaded.is_some_and(|access| access.reads(list))
        })
    }

    fn follow(&mut self, page: PageId, before: Option<AccessListId>, after: Option<AccessListId>) {
        let was_seen = before.is_some_and(|list| self.before.reads(list));
        let earlier = match self.fates.entry(page) {
            Entry::Vacant(place) => {
                place.insert(Fate {
                    was_seen,
                    list: after,
                });
                return;
            }
            Entry::Occupied(mut place) => place.insert(Fate {
                list: after,
                ..*place.get()
            }),
        };
        if !self.may_read(before) && !self.may_read(earlier.list) {
            return;
        }
        // It was on that list in between. Only if access stayed as it was is it certain who could read it.
        if self.reloaded.is_some() {
            self.is_uncertain = true;
        } else if let Some(fate) = self.fates.get_mut(&page) {
            fate.was_seen = true;
        }
    }

    fn events(self) -> Vec<WorkspaceEvent> {
        if self.count > PageIds::MAX || self.is_uncertain {
            return vec![WorkspaceEvent::TreeChanged];
        }
        let now = self.reloaded.unwrap_or(self.before);
        let (mut changed, mut removed) = (Vec::new(), Vec::new());
        for (page, fate) in self.fates {
            if fate.list.is_some_and(|list| now.reads(list)) {
                changed.push(page);
            } else if fate.was_seen {
                removed.push(page);
            }
        }
        [
            (!removed.is_empty()).then_some(WorkspaceEvent::PagesRemoved { page_ids: removed }),
            (!changed.is_empty()).then_some(WorkspaceEvent::PagesChanged { page_ids: changed }),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

#[cfg(test)]
#[path = "feed_tests.rs"]
mod tests;
