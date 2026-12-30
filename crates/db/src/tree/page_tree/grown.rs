//! The part of the tree that is there so far, while it grows level by level.

use std::collections::HashSet;

use zettel_api::{TreeDepth, TreeItem, TreeItemId};

use super::List;
use super::rows::{PageLine, Parents};

/// Where an item is among those that are there.
type At = usize;

/// Some items to look below, each with its place in [`Grown`].
#[derive(Debug, Default)]
pub(super) struct Wanted {
    pub(super) parents: Parents,
    items: Vec<At>,
}

/// What is below the newest items and has room. A space and a page are asked in different ways.
#[derive(Debug, Default)]
pub(super) struct NextLevel {
    pub(super) in_spaces: Wanted,
    pub(super) in_pages: Wanted,
}

/// The items in the order in which they were found: level by level, and in each as people see them.
#[derive(Debug)]
pub(super) struct Grown {
    items: Vec<TreeItem>,
    /// What each of them is below, if that is here.
    above: Vec<Option<At>>,
    /// A page that somebody moves meanwhile can be found two times.
    known: HashSet<TreeItemId>,
    /// How many more there may be.
    room: u16,
    /// Below these nobody has looked yet.
    newest: Vec<At>,
}

impl Grown {
    /// With what the list is about, if that is to be shown, and room for this many more.
    pub(super) fn new(start: Option<TreeItem>, room: u16) -> Self {
        Self {
            known: start.iter().map(TreeItem::id).collect(),
            above: start.iter().map(|_| None).collect(),
            items: start.into_iter().collect(),
            room,
            newest: Vec::new(),
        }
    }

    /// Takes as much of the list as there is room for. Answers with the item behind which it goes on, if there is
    /// more: the last one that is shown.
    pub(super) fn begin(&mut self, list: List) -> Option<TreeItemId> {
        let start = (!self.items.is_empty()).then_some(0);
        let is_cut = list.held.len() + list.detached.len() > usize::from(self.room);
        let held = list.held.into_iter().map(|item| (item, start));
        let detached = list.detached.into_iter().map(|item| (item, None));
        for (item, above) in held.chain(detached).take(self.room.into()) {
            self.push(item, above);
        }
        self.items.last().filter(|_| is_cut).map(TreeItem::id)
    }

    fn push(&mut self, item: TreeItem, above: Option<At>) {
        if self.room == 0 || !self.known.insert(item.id()) {
            return;
        }
        self.room -= 1;
        self.newest.push(self.items.len());
        self.items.push(item);
        self.above.push(above);
    }

    /// What to ask for next: below the newest items, in their order, until there is no more room. `None` when nothing
    /// is missing on the levels that are wanted, or no room is left.
    pub(super) fn next_level(&mut self, depth: TreeDepth) -> Option<NextLevel> {
        let mut next = NextLevel::default();
        let (mut room, mut is_empty) = (self.room, true);
        for at in std::mem::take(&mut self.newest) {
            let item = self.items.get(at)?;
            let most = item.subpages().get().min(room);
            if most == 0 || item.depth() >= depth.get() {
                continue;
            }
            let wanted = match item {
                TreeItem::Space { .. } => &mut next.in_spaces,
                TreeItem::Page { .. } | TreeItem::Database { .. } => &mut next.in_pages,
            };
            wanted.parents.push(item.id().0, most);
            wanted.items.push(at);
            (room, is_empty) = (room - most, false);
        }
        (!is_empty).then_some(next)
    }

    /// Adds what was found below `wanted`, each page with the number of its parent there.
    pub(super) fn add(&mut self, wanted: &Wanted, found: Vec<(usize, PageLine)>) {
        for (parent, page) in found {
            let above = wanted.items.get(parent).copied();
            let parent = above.and_then(|at| self.items.get(at));
            if let Some(parent) = parent {
                let item = page.below(parent);
                self.push(item, above);
            }
        }
    }

    /// Each item right before what is below it.
    pub(super) fn in_reading_order(self) -> Vec<TreeItem> {
        let mut below = vec![Vec::new(); self.items.len()];
        let mut open = Vec::new();
        // From the last to the first, because the last one that is put on a pile is the first one taken off.
        for (at, above) in self.above.iter().enumerate().rev() {
            match above.and_then(|above| below.get_mut(above)) {
                Some(siblings) => siblings.push(at),
                None => open.push(at),
            }
        }
        let mut place = vec![0; self.items.len()];
        let mut places = 0..;
        while let Some(at) = open.pop() {
            if let (Some(own), Some(next)) = (place.get_mut(at), places.next()) {
                *own = next;
            }
            open.append(&mut below.get_mut(at).map(std::mem::take).unwrap_or_default());
        }
        let mut items: Vec<(usize, TreeItem)> = place.into_iter().zip(self.items).collect();
        items.sort_by_key(|(place, _)| *place);
        items.into_iter().map(|(_, item)| item).collect()
    }
}

#[cfg(test)]
mod tests {
    use zettel_api::{PageId, PageTitle, SpaceId, SpaceName, SubpageCount};

    use super::*;

    fn count(subpages: u16) -> SubpageCount {
        SubpageCount::try_from(subpages).unwrap()
    }

    fn space(name: &str, subpages: u16) -> TreeItem {
        TreeItem::Space {
            id: SpaceId::generate(),
            title: SpaceName::try_from(name.to_owned()).unwrap(),
            icon: None,
            depth: 0,
            subpages: count(subpages),
        }
    }

    fn page(title: &str, depth: u8, subpages: u16) -> TreeItem {
        TreeItem::Page {
            id: PageId::generate(),
            title: PageTitle::try_from(title.to_owned()).unwrap(),
            icon: None,
            depth,
            subpages: count(subpages),
            detached: false,
        }
    }

    fn line(title: &str, subpages: u16) -> PageLine {
        PageLine::plain(title, count(subpages))
    }

    fn depth(depth: u8) -> TreeDepth {
        TreeDepth::try_from(depth).unwrap()
    }

    fn shown(grown: Grown) -> Vec<(String, u8)> {
        let items = grown.in_reading_order();
        let shown = items.iter().map(|it| (it.title().to_owned(), it.depth()));
        shown.collect()
    }

    fn expected(items: &[(&str, u8)]) -> Vec<(String, u8)> {
        items
            .iter()
            .map(|(title, depth)| ((*title).to_owned(), *depth))
            .collect()
    }

    #[test]
    fn levels_are_filled_one_after_the_other_and_read_from_top_to_bottom() {
        let mut grown = Grown::new(None, 6);
        let list = List {
            held: vec![space("A", 2), space("B", 3)],
            detached: vec![page("Z", 0, 1)],
        };
        assert_eq!(grown.begin(list), None);
        let next = grown.next_level(depth(5)).unwrap();
        // Three have room: both pages of A, one of B, and none of Z.
        assert_eq!(
            next.in_spaces.parents,
            Parents::of(&grown.items[..2], &[2, 1])
        );
        assert_eq!(next.in_pages.parents, Parents::default());
        let found = vec![(0, line("A1", 9)), (0, line("A2", 0)), (1, line("B1", 0))];
        grown.add(&next.in_spaces, found);
        assert!(grown.next_level(depth(5)).is_none(), "it is full");
        let all = [
            ("A", 0),
            ("A1", 1),
            ("A2", 1),
            ("B", 0),
            ("B1", 1),
            ("Z", 0),
        ];
        assert_eq!(shown(grown), expected(&all));
    }

    #[test]
    fn nothing_is_asked_for_below_the_last_level() {
        let mut grown = Grown::new(Some(page("Start", 0, 2)), 10);
        let list = List {
            held: vec![page("One", 1, 4), page("Two", 1, 4)],
            detached: vec![page("Apart", 0, 1)],
        };
        assert_eq!(grown.begin(list), None);
        // What is on the first level has one level more below it.
        let next = grown.next_level(depth(1)).unwrap();
        assert_eq!(next.in_pages.parents, Parents::of(&grown.items[3..], &[1]));
        grown.add(&next.in_pages, vec![(0, line("Below", 7))]);
        assert!(grown.next_level(depth(1)).is_none());
        let all = [
            ("Start", 0),
            ("One", 1),
            ("Two", 1),
            ("Apart", 0),
            ("Below", 1),
        ];
        assert_eq!(shown(grown), expected(&all));
    }

    #[test]
    fn a_list_that_is_cut_goes_on_behind_the_last_that_is_shown() {
        let (one, two) = (page("One", 1, 0), page("Two", 1, 0));
        let list = || List {
            held: vec![one.clone(), two.clone()],
            detached: Vec::new(),
        };
        assert_eq!(Grown::new(None, 1).begin(list()), Some(one.id()));
        assert_eq!(Grown::new(None, 2).begin(list()), None);
        // Behind what it is about, if there is room for nothing else.
        let start = page("Start", 0, 2);
        let mut alone = Grown::new(Some(start.clone()), 0);
        assert_eq!(alone.begin(list()), Some(start.id()));
        assert_eq!(shown(alone), expected(&[("Start", 0)]));
    }

    #[test]
    fn a_page_that_was_moved_meanwhile_is_there_once() {
        let mut grown = Grown::new(None, 10);
        let list = List {
            held: vec![page("A", 0, 1), page("B", 0, 1)],
            detached: Vec::new(),
        };
        grown.begin(list);
        let next = grown.next_level(depth(5)).unwrap();
        let moved = line("Moved", 0);
        grown.add(&next.in_pages, vec![(0, moved.clone()), (1, moved)]);
        let all = [("A", 0), ("Moved", 1), ("B", 0)];
        assert_eq!(shown(grown), expected(&all));
    }
}
