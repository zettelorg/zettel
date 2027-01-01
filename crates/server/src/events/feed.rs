//! What a client is told about the commits that its socket hears of. No input and output here: see
//! `watch.rs`.
//!
//! A client must never get the id of a page that its reader could see at no time. What they can read is
//! known at two moments only: when their lists were loaded last, and when they are loaded again after a
//! change of access. Several commits may lie between, and a page may have been on other lists meanwhile.
//! So whatever was heard since the last time is looked at together, as a [`Backlog`]: where a page was at
//! its beginning and where it is at its end is certain, and only that gives the page a name. For anything
//! that might have been readable in between, the client is told to fetch the tree, without a name.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use zettel_api::{AccessListId, PageId, WorkspaceEvent, WorkspaceId, WorkspaceRole};
use zettel_db::{
    Committed, PageIds, PageSet, Principal, ReadableLists, Readers, Scope, WorkspaceSignal,
};

use super::goodbye::Goodbye;
use crate::auth::{credential_end, has_token, session_of};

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

    fn reads_any(&self, lists: &[AccessListId]) -> bool {
        lists.iter().any(|list| self.reads(*list))
    }

    fn is_among(&self, readers: &Readers) -> bool {
        match readers {
            Readers::People(people) => people.contains(&self.scope.user_id()),
            Readers::Everyone => self.scope.shown_role() > WorkspaceRole::Guest,
            Readers::Of(lists) => self.reads_any(lists),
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
                let end = signals
                    .iter()
                    .find_map(|signal| credential_end(&self.caller, signal));
                return end.map_or(Ok(()), |end| Err(end.into()));
            }
            Committed::Workspace { id, .. } if *id != self.workspace => return Ok(()),
            Committed::Workspace { signals, .. } => signals,
        };
        let mut changes_access = false;
        for signal in signals {
            match signal {
                WorkspaceSignal::WorkspaceDeleted => return Err(Goodbye::WorkspaceDeleted),
                WorkspaceSignal::TokenEnded(id) if has_token(&self.caller, *id) => {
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
                | WorkspaceSignal::InboxChanged(_)
                | WorkspaceSignal::TagsChanged(_)
                | WorkspaceSignal::SearchedAnew(_)
                | WorkspaceSignal::SearchedLater(_)
                | WorkspaceSignal::Values { .. }
                | WorkspaceSignal::PropertiesChanged { .. } => {}
            }
        }
        backlog.access_changes += usize::from(changes_access);
        backlog.commits.push(commit);
        Ok(())
    }

    pub(super) fn is_program(&self) -> bool {
        session_of(&self.caller).is_none()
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
    let mut pages = Pages::new(before, reloaded);
    // Pages of which only the values changed are followed apart, and by the same rule: no reader is told the
    // id of one that they could see at no time. So it goes with them where they are put afterwards.
    let mut values = Pages::new(before, reloaded);
    let mut others = Others::default();
    let mut is_touched = false;
    // A program for one space hears of pages and spaces that it can read, and nothing else.
    let is_confined = after.scope.is_confined();
    // What every member who is no guest knows without reading a page: who is here, and the names of tags and of
    // the properties of the workspace.
    let is_told_as_member = !is_confined && after.scope.require(WorkspaceRole::Member).is_ok();
    // Whom this socket tells what is one person's alone. A program for one space is told nothing of what is
    // outside of it, and so none of that.
    let person = (!is_confined).then(|| before.scope.user_id());
    let signals = backlog.commits.iter().filter_map(|commit| match &**commit {
        Committed::Workspace { signals, .. } => Some(signals),
        Committed::Account(_) | Committed::Resync => None,
    });
    for signal in signals.flatten() {
        match signal {
            WorkspaceSignal::Pages(set) => {
                pages.add(set);
                values.go_with(set);
            }
            WorkspaceSignal::Values { list, page_ids } => {
                values.follow_all(Some(*list), Some(*list), page_ids);
            }
            WorkspaceSignal::PropertiesChanged {
                known,
                lists,
                databases,
            } => {
                let is_known = known.includes(is_told_as_member) || after.reads_any(lists);
                others.properties.changed(is_known, databases, after);
            }
            WorkspaceSignal::SpacesChanged(list) => {
                others.spaces |= before.reads(*list) || after.reads(*list);
            }
            WorkspaceSignal::MembersChanged => others.members |= is_told_as_member,
            WorkspaceSignal::WorkspaceChanged => others.workspace |= !is_confined,
            WorkspaceSignal::FavoritesChanged(user) => others.favorites |= person == Some(*user),
            // Only to those whom it names, and each of them could read the page when it was written.
            WorkspaceSignal::InboxChanged(people) => {
                others.inbox |= person.is_some_and(|person| people.contains(&person));
            }
            WorkspaceSignal::TagsChanged(lists) => {
                // Whoever has lost a page with it since is told that access changed, and fetches the tags too.
                others.tags |= is_told_as_member || after.reads_any(lists);
            }
            // `hear` has seen to these.
            WorkspaceSignal::WorkspaceDeleted | WorkspaceSignal::TokenEnded(_) => {}
            // Not for browsers: they hear of the page itself, or of the tag.
            WorkspaceSignal::BodyProjected(_)
            | WorkspaceSignal::SearchedAnew(_)
            | WorkspaceSignal::SearchedLater(_) => {}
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
    let values = values.sorted();
    // Too many to name, or one that must not be named: ask again for what is on the screen. Whoever is told
    // that access changed does that anyway, and is not told how many they were: they may have been gone
    // before the reader could see the list they were on.
    if values.is_none() && !others.access {
        others.properties = OfProperties::Any;
    }
    events.extend(values.and_then(Named::values_changed));
    if others.access {
        // The client fetches the tree anyway, and this would tell the same of the pages of the tree.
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
    inbox: bool,
    tags: bool,
    properties: OfProperties,
}

/// Which databases show the properties that changed, as far as the reader can open them.
#[derive(Debug, Default)]
enum OfProperties {
    #[default]
    Nothing,
    These(BTreeSet<PageId>),
    /// It can be any of them, or they are too many to name.
    Any,
}

impl OfProperties {
    /// One has changed that `databases` show. Nobody is told that who does not know of it: whoever has lost what
    /// showed it since is told that access changed, and asks again too.
    fn changed(&mut self, is_known: bool, databases: &[(PageId, AccessListId)], after: &Access) {
        if is_known {
            let seen = databases.iter().filter(|(_, list)| after.reads(*list));
            self.shown_by(seen.map(|(page, _)| *page));
        }
    }

    fn shown_by(&mut self, databases: impl Iterator<Item = PageId>) {
        let mut all = match std::mem::take(self) {
            Self::Nothing => BTreeSet::new(),
            Self::These(all) => all,
            Self::Any => {
                *self = Self::Any;
                return;
            }
        };
        all.extend(databases);
        *self = if all.len() > PageIds::MAX {
            Self::Any
        } else {
            Self::These(all)
        };
    }

    fn event(&self) -> Option<WorkspaceEvent> {
        let database_ids = match self {
            Self::Nothing => return None,
            Self::These(all) => Some(all.iter().copied().collect()),
            Self::Any => None,
        };
        Some(WorkspaceEvent::PropertiesChanged { database_ids })
    }
}

impl Others {
    fn events(&self) -> impl Iterator<Item = WorkspaceEvent> {
        [
            (self.access, WorkspaceEvent::AccessChanged),
            (self.spaces, WorkspaceEvent::SpacesChanged),
            (self.members, WorkspaceEvent::MembersChanged),
            (self.workspace, WorkspaceEvent::WorkspaceChanged),
            (self.favorites, WorkspaceEvent::FavoritesChanged),
            (self.inbox, WorkspaceEvent::InboxChanged),
            (self.tags, WorkspaceEvent::TagsChanged),
        ]
        .into_iter()
        .filter_map(|(has_changed, event)| has_changed.then_some(event))
        .chain(self.properties.event())
    }
}

/// The list that the pages of `set` were on, the one that they are on, and the pages. `None` is the trash.
fn places(set: &PageSet) -> (Option<AccessListId>, Option<AccessListId>, &[PageId]) {
    match set {
        PageSet::Appeared { after, page_ids } => (None, Some(*after), page_ids),
        PageSet::Disappeared { before, page_ids } => (Some(*before), None, page_ids),
        PageSet::Changed {
            before,
            after,
            page_ids,
        } => (Some(*before), Some(*after), page_ids),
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

/// The pages that the reader can open now, and those that they have seen and cannot.
struct Named {
    changed: Vec<PageId>,
    removed: Vec<PageId>,
}

impl Named {
    /// The event about pages of which only the values changed. One that the reader cannot open any more
    /// is not in it: they hear that it is gone when it is.
    fn values_changed(self) -> Option<WorkspaceEvent> {
        let page_ids = self.changed;
        (!page_ids.is_empty()).then_some(WorkspaceEvent::ValuesChanged { page_ids })
    }
}

impl<'a> Pages<'a> {
    fn new(before: &'a Access, reloaded: Option<&'a Access>) -> Self {
        Self {
            before,
            reloaded,
            count: 0,
            fates: BTreeMap::new(),
            is_uncertain: false,
        }
    }

    fn add(&mut self, set: &PageSet) {
        let (before, after, page_ids) = places(set);
        self.follow_all(before, after, page_ids);
    }

    /// The pages of `set` that are followed already are where it has put them. It begins to follow none: a
    /// page whose values changed where the reader could not see it is not named for having moved.
    fn go_with(&mut self, set: &PageSet) {
        let (_, after, page_ids) = places(set);
        for page in page_ids {
            if let Some(fate) = self.fates.get_mut(page) {
                fate.list = after;
            }
        }
    }

    /// Pages that were on one list and are on another now. `None` is the trash.
    fn follow_all(
        &mut self,
        before: Option<AccessListId>,
        after: Option<AccessListId>,
        page_ids: &[PageId],
    ) {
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

    /// `None` if they are too many to name, or if the reader might have seen one that must not be named.
    fn sorted(self) -> Option<Named> {
        if self.count > PageIds::MAX || self.is_uncertain {
            return None;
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
        Some(Named { changed, removed })
    }

    fn events(self) -> Vec<WorkspaceEvent> {
        let Some(Named { changed, removed }) = self.sorted() else {
            return vec![WorkspaceEvent::TreeChanged];
        };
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
