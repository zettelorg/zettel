//! What a workspace should be after each change, worked out in memory from the rules alone: which page is
//! where, which access list it has, what is in the trash, and what everybody may do.

use std::collections::{BTreeMap, HashMap};

use zettel_api::{
    AccessLevel, AccessListId, ApiErrorCode, PageId, ParentRef, Placement, RestorePlace, SpaceId,
    UserId,
};
use zettel_test_support::fixtures::TestSpace;

/// A list that belongs to a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Own {
    pub(super) list: AccessListId,
    pub(super) is_restricted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Node {
    pub(super) parent: Option<PageId>,
    pub(super) space: SpaceId,
    pub(super) own: Option<Own>,
    pub(super) trash_root: Option<PageId>,
}

#[derive(Debug, Clone)]
pub(super) struct Model {
    pub(super) spaces: [TestSpace; 2],
    pub(super) pages: BTreeMap<PageId, Node>,
    pub(super) grants: HashMap<AccessListId, HashMap<UserId, AccessLevel>>,
    pub(super) guest: UserId,
}

/// Why something is refused.
pub(super) type Allowed<T = ()> = Result<T, ApiErrorCode>;

fn at_least(need: AccessLevel, level: Option<AccessLevel>) -> Allowed {
    match level {
        None => Err(ApiErrorCode::NotFound),
        Some(level) if level < need => Err(ApiErrorCode::Forbidden),
        Some(_) => Ok(()),
    }
}

impl Model {
    fn granted(&self, list: AccessListId, who: UserId) -> Option<AccessLevel> {
        let level = self.grants.get(&list)?.get(&who).copied()?;
        let is_guest = who == self.guest;
        Some(if is_guest {
            level.min(AccessLevel::Edit)
        } else {
            level
        })
    }

    pub(super) fn default_list(&self, space: SpaceId) -> AccessListId {
        let [one, two] = self.spaces;
        if space == one.id { one.list } else { two.list }
    }

    fn above(&self, page: PageId) -> AccessListId {
        let node = self.pages[&page];
        match node.parent {
            Some(parent) => self.list(parent),
            None => self.default_list(node.space),
        }
    }

    /// The nearest list on the way up.
    pub(super) fn list(&self, page: PageId) -> AccessListId {
        let own = self.pages[&page].own;
        own.map_or_else(|| self.above(page), |own| own.list)
    }

    /// The list that a page's own one adds to.
    pub(super) fn inherits_from(&self, page: PageId) -> Option<AccessListId> {
        let own = self.pages[&page].own?;
        (!own.is_restricted).then(|| self.above(page))
    }

    pub(super) fn level(&self, who: UserId, page: PageId) -> Option<AccessLevel> {
        let mut best = None;
        let mut at = page;
        loop {
            let node = self.pages[&at];
            if let Some(own) = node.own {
                best = best.max(self.granted(own.list, who));
                if own.is_restricted {
                    return best;
                }
            }
            let Some(parent) = node.parent else {
                return best.max(self.granted(self.default_list(node.space), who));
            };
            at = parent;
        }
    }

    fn children(&self, page: PageId) -> impl Iterator<Item = PageId> {
        let pages = self.pages.iter();
        pages
            .filter(move |(_, node)| node.parent == Some(page))
            .map(|(id, _)| *id)
    }

    /// `page` and what is below it, but not below, nor with, a page for which `goes_on` says no.
    fn subtree(&self, page: PageId, goes_on: impl Fn(PageId) -> bool) -> Vec<PageId> {
        let mut found = vec![page];
        let mut next = 0;
        while let Some(page) = found.get(next).copied() {
            found.extend(self.children(page).filter(|child| goes_on(*child)));
            next += 1;
        }
        found
    }

    fn is_live(&self, page: PageId) -> bool {
        self.pages[&page].trash_root.is_none()
    }

    fn live(&self, who: UserId, page: PageId, need: AccessLevel) -> Allowed {
        at_least(need, self.level(who, page))?;
        if self.is_live(page) {
            Ok(())
        } else {
            Err(ApiErrorCode::PageTrashed)
        }
    }

    fn trashed(&self, who: UserId, page: PageId, need: AccessLevel) -> Allowed<PageId> {
        at_least(need, self.level(who, page))?;
        self.pages[&page].trash_root.ok_or(ApiErrorCode::Conflict)
    }

    fn place(&self, who: UserId, place: ParentRef) -> Allowed {
        match place {
            ParentRef::Space { space_id } => {
                let level = self.granted(self.default_list(space_id), who);
                at_least(AccessLevel::Edit, level)
            }
            ParentRef::Page { page_id } => self.live(who, page_id, AccessLevel::Edit),
        }
    }

    pub(super) fn create(&self, who: UserId, place: ParentRef) -> Allowed<Node> {
        self.place(who, place)?;
        let (space, parent) = self.at(place);
        Ok(Node {
            parent,
            space,
            own: None,
            trash_root: None,
        })
    }

    fn at(&self, place: ParentRef) -> (SpaceId, Option<PageId>) {
        match place {
            ParentRef::Space { space_id } => (space_id, None),
            ParentRef::Page { page_id } => (self.pages[&page_id].space, Some(page_id)),
        }
    }

    pub(super) fn relocate(
        &mut self,
        who: UserId,
        page: PageId,
        place: ParentRef,
        agrees: bool,
    ) -> Allowed {
        self.live(who, page, AccessLevel::Edit)?;
        self.place(who, place)?;
        let subtree = self.subtree(page, |_| true);
        let (space, parent) = self.at(place);
        if parent.is_some_and(|parent| subtree.contains(&parent)) {
            return Err(ApiErrorCode::Conflict);
        }
        let there = parent.map_or_else(|| self.default_list(space), |parent| self.list(parent));
        let is_alone = self.pages[&page].own.is_some_and(|own| own.is_restricted);
        if !is_alone && there != self.above(page) {
            at_least(AccessLevel::Full, self.level(who, page))?;
            if !agrees {
                return Err(ApiErrorCode::AccessWouldChange);
            }
        }
        for page in subtree {
            self.change(page, |node| node.space = space);
        }
        self.change(page, |node| node.parent = parent);
        Ok(())
    }

    pub(super) fn change(&mut self, page: PageId, change: impl FnOnce(&mut Node)) {
        if let Some(node) = self.pages.get_mut(&page) {
            change(node);
        }
    }

    pub(super) fn trash(&mut self, who: UserId, page: PageId) -> Allowed {
        self.live(who, page, AccessLevel::Edit)?;
        for below in self.subtree(page, |page| self.is_live(page)) {
            self.change(below, |node| node.trash_root = Some(page));
        }
        Ok(())
    }

    fn can_go_back(&self, page: PageId) -> bool {
        let node = self.pages[&page];
        node.trash_root == Some(page) && node.parent.is_none_or(|parent| self.is_live(parent))
    }

    /// `into` is another place, and whether the caller agrees to what that changes.
    pub(super) fn restore(
        &mut self,
        who: UserId,
        page: PageId,
        into: Option<(ParentRef, bool)>,
    ) -> Allowed {
        let root = self.trashed(who, page, AccessLevel::Edit)?;
        if into.is_none() && !self.can_go_back(page) {
            return Err(ApiErrorCode::ParentTrashed);
        }
        let together = |page: PageId| self.pages[&page].trash_root == Some(root);
        for below in self.subtree(page, together) {
            self.change(below, |node| node.trash_root = None);
        }
        into.map_or(Ok(()), |(place, agrees)| {
            self.relocate(who, page, place, agrees)
        })
    }

    pub(super) fn purge(&mut self, who: UserId, page: PageId) -> Allowed {
        self.trashed(who, page, AccessLevel::Full)?;
        let is_full = |page| self.level(who, page) == Some(AccessLevel::Full);
        let doomed = self.subtree(page, is_full);
        let others = |parent: &PageId| {
            self.children(*parent)
                .filter(|child| !doomed.contains(child))
        };
        let kept: Vec<PageId> = doomed.iter().flat_map(others).collect();
        for page in &kept {
            let below = self.subtree(*page, |_| true);
            for each in &below {
                let root = self.pages[each].trash_root;
                if !root.is_some_and(|root| below.contains(&root)) {
                    self.change(*each, |node| node.trash_root = Some(*page));
                }
            }
            self.change(*page, |node| node.parent = None);
        }
        for page in doomed {
            self.pages.remove(&page);
        }
        Ok(())
    }

    fn is_restricted(&self, page: PageId) -> bool {
        self.pages[&page].own.is_some_and(|own| own.is_restricted)
    }

    /// Which pages are copied, the first one first, and how many the caller is told are left out.
    pub(super) fn duplicate(
        &self,
        who: UserId,
        page: PageId,
        all: bool,
    ) -> Allowed<(Vec<PageId>, u32)> {
        self.live(who, page, AccessLevel::View)?;
        let node = self.pages[&page];
        let space_id = node.space;
        let place = node
            .parent
            .map_or(ParentRef::Space { space_id }, |page_id| ParentRef::Page {
                page_id,
            });
        let is_refused =
            self.place(who, place).is_err() || (self.is_restricted(page) && who == self.guest);
        if is_refused {
            return Err(ApiErrorCode::Forbidden);
        }
        if !all {
            return Ok((vec![page], 0));
        }
        let copied = self.subtree(page, |page| self.is_live(page) && !self.is_restricted(page));
        let live = self.subtree(page, |page| self.is_live(page));
        let left_out = live
            .iter()
            .skip(1)
            .filter(|below| self.is_restricted(**below) && self.level(who, **below).is_some());
        Ok((copied, u32::try_from(left_out.count()).unwrap_or(u32::MAX)))
    }

    /// The live pages that somebody sees, with what they may know of where each is.
    pub(super) fn tree(
        &self,
        who: UserId,
    ) -> Vec<(PageId, Option<SpaceId>, Placement, AccessLevel)> {
        let pages = self.pages.iter().filter(|(page, _)| self.is_live(**page));
        let seen = pages.filter_map(|(page, node)| {
            let level = self.level(who, *page)?;
            let placement = match node.parent {
                None => Placement::Root,
                Some(parent_id) if self.level(who, parent_id).is_some() => {
                    Placement::Child { parent_id }
                }
                Some(_) => Placement::Detached,
            };
            let opens = self.granted(self.default_list(node.space), who).is_some();
            Some((*page, opens.then_some(node.space), placement, level))
        });
        seen.collect()
    }

    /// The lines of somebody's trash, by the id of the page.
    pub(super) fn trash_list(&self, who: UserId) -> Vec<(PageId, AccessLevel, RestorePlace)> {
        let pages = self.pages.iter().filter(|(page, _)| !self.is_live(**page));
        let listed = pages.filter_map(|(page, node)| {
            let level = self.level(who, *page)?;
            let above_is_hidden = node
                .parent
                .is_none_or(|above| self.level(who, above).is_none());
            if node.trash_root != Some(*page) && !above_is_hidden {
                return None;
            }
            let restore = match (level < AccessLevel::Edit, self.can_go_back(*page)) {
                (true, _) => RestorePlace::NotAllowed,
                (false, true) => RestorePlace::Original,
                (false, false) => RestorePlace::Choose,
            };
            Some((*page, level, restore))
        });
        listed.collect()
    }
}
