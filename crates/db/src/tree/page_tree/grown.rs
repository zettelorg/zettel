//! The part of the tree that is there so far, while it grows level by level.

use zettel_api::{Limit, PageTree, TreeCursor, TreeDepth, TreeItem, TreeItemKind};

use super::lists::Listed;
use super::rows::{In, LineIn, Parents};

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

/// The items in the order in which they were found: what was asked for, and then level by level.
#[derive(Debug)]
pub(super) struct Grown {
    items: Vec<TreeItem>,
    /// What each of them is below, if that is here.
    above: Vec<Option<At>>,
    /// How many of them, from the first one, were asked for by their id.
    asked: usize,
    /// How many more there may be.
    room: u16,
    /// Below these nobody has looked yet.
    newest: Vec<At>,
}

impl Grown {
    pub(super) fn new(limit: Limit<PageTree>) -> Self {
        Self {
            items: Vec::new(),
            above: Vec::new(),
            asked: 0,
            room: limit.get(),
            newest: Vec::new(),
        }
    }

    /// Adds something that was asked for by its id. It takes no room, so whatever is asked for is in the answer.
    pub(super) fn show(&mut self, item: TreeItem) -> At {
        self.asked += 1;
        self.put(item, None)
    }

    fn put(&mut self, item: TreeItem, above: Option<At>) -> At {
        self.items.push(item);
        self.above.push(above);
        self.items.len() - 1
    }

    /// Adds something that was found, and takes the room for it.
    fn push(&mut self, item: TreeItem, above: Option<At>) {
        self.room = self.room.saturating_sub(1);
        let at = self.put(item, above);
        self.newest.push(at);
    }

    /// The first of what was asked for, if each of them that has anything below it has more than there is room for. Its
    /// list has to be cut then, or nobody would ever get any of them.
    pub(super) fn too_long(&self) -> Option<(At, TreeItem)> {
        let has_some = |(_, item): &(At, &TreeItem)| item.subpages().get() > 0;
        let mut lists = self.items.iter().enumerate().filter(has_some);
        let (at, first) = lists.next()?;
        let is_too_long = |item: &TreeItem| item.subpages().get() > self.room;
        let are_all = is_too_long(first) && lists.all(|(_, item)| is_too_long(item));
        are_all.then(|| (at, first.clone()))
    }

    /// Has the next level begin below what was asked for.
    pub(super) fn look_below_all(&mut self) {
        self.newest = (0..self.items.len()).collect();
    }

    /// Takes as much of a list as there is room for, in `above` if that is here. Answers with where it goes on if there is
    /// more.
    pub(super) fn start_with(
        &mut self,
        mut list: Vec<Listed>,
        above: Option<At>,
    ) -> Option<TreeCursor> {
        let room = usize::from(self.room);
        let is_cut = list.len() > room;
        list.truncate(room);
        let last = list.last().filter(|_| is_cut);
        let next = last.map(|last| last.place.clone().into());
        for Listed { item, .. } in list {
            let above = above.filter(|_| !item.is_detached());
            self.push(item, above);
        }
        next
    }

    /// Whether what is below an item goes into the tree by itself. The rows of a database can be very many, so they are
    /// for whoever asks for that database.
    fn opens(&self, at: At, item: &TreeItem) -> bool {
        match item.kind() {
            TreeItemKind::Space | TreeItemKind::Page => true,
            TreeItemKind::Database => at < self.asked,
        }
    }

    /// The lists below the newest items that are to be there: whole ones only, and the shortest first, so that as few as
    /// possible are left to be asked for. `None` when nothing is missing on the levels that are wanted, or nothing more
    /// has room.
    pub(super) fn next_level(&mut self, depth: TreeDepth) -> Option<NextLevel> {
        let newest = std::mem::take(&mut self.newest);
        let items = newest
            .into_iter()
            .filter_map(|at| Some((at, self.items.get(at)?)));
        let mut lists: Vec<(At, &TreeItem)> = items
            .filter(|(at, item)| {
                item.subpages().get() > 0 && item.depth() < depth.get() && self.opens(*at, item)
            })
            .collect();
        lists.sort_by_key(|(_, item)| item.subpages());
        let (mut next, mut room) = (NextLevel::default(), self.room);
        for (at, item) in lists {
            let size = item.subpages().get();
            let Some(left) = room.checked_sub(size) else {
                break;
            };
            let wanted = match In::from(item.kind()) {
                In::Spaces => &mut next.in_spaces,
                In::Pages => &mut next.in_pages,
            };
            wanted.parents.push(item.id().0, size);
            wanted.items.push(at);
            room = left;
        }
        (room < self.room).then_some(next)
    }

    /// Adds what was found below `wanted`.
    pub(super) fn add(&mut self, wanted: &Wanted, found: Vec<LineIn>) {
        for LineIn { parent, page, .. } in found {
            let above = wanted.items.get(parent).copied();
            let spot = above.and_then(|at| self.items.get(at));
            if let Some(spot) = spot.map(TreeItem::inside) {
                self.push(page.at(spot), above);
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
    use zettel_api::{
        ListLimit, PageId, PageKind, PageSpot, PageTitle, Position, SpaceId, SubpageCount,
        TreePlace, TreeThing,
    };

    use super::super::rows::PageLine;
    use super::*;

    fn count(subpages: u16) -> SubpageCount {
        SubpageCount::try_from(subpages).unwrap()
    }

    fn space(name: &str, subpages: u16) -> TreeItem {
        let thing = TreeThing::Space(SpaceId::generate());
        TreeItem::new(thing, PageTitle::nearest(name), None, count(subpages))
    }

    fn page(title: &str, subpages: u16) -> TreeItem {
        let spot = PageSpot::Top {
            space_id: SpaceId::generate(),
            depth: 0,
        };
        PageLine::plain(title, PageKind::Page, count(subpages)).at(spot)
    }

    fn database(title: &str, rows: u16) -> TreeItem {
        let apart = PageSpot::Detached { space_id: None };
        PageLine::plain(title, PageKind::Database, count(rows)).at(apart)
    }

    /// The first items of a list that is not below anything.
    fn listed(items: &[&TreeItem]) -> Vec<Listed> {
        let place = |item: &TreeItem| TreePlace::Detached {
            space_id: None,
            id: PageId(item.id().0),
        };
        let listed = items.iter().map(|item| Listed {
            item: (*item).clone(),
            place: place(item),
        });
        listed.collect()
    }

    /// As many pages without anything below them as each of the parents has.
    fn found(wanted: &Wanted, names: &[&str]) -> Vec<LineIn> {
        let lines = names.iter().enumerate().map(|(parent, titles)| {
            assert!(parent < wanted.items.len());
            titles.split(' ').map(move |title| LineIn {
                parent,
                position: Position::try_from("a0".to_owned()).unwrap(),
                page: PageLine::plain(title, PageKind::Page, SubpageCount::MIN),
            })
        });
        lines.flatten().collect()
    }

    fn grown(limit: u16) -> Grown {
        Grown::new(Limit::read(ListLimit::try_from(limit).ok()).unwrap())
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
        let expected = items.iter().map(|(title, at)| ((*title).to_owned(), *at));
        expected.collect()
    }

    #[test]
    fn a_list_is_there_as_a_whole_or_not_at_all_and_the_shortest_come_first() {
        let mut grown = grown(8);
        let (a, b, c) = (space("A", 3), space("B", 2), space("C", 1));
        let z = page("Z", 1);
        assert_eq!(grown.start_with(listed(&[&a, &b, &c, &z]), None), None);
        // Four have room. Of A there would be only a part, so there is none of it.
        let next = grown.next_level(depth(5)).unwrap();
        assert_eq!(next.in_spaces.parents, Parents::whole(&[&c, &b]));
        assert_eq!(next.in_pages.parents, Parents::whole(&[&z]));
        let of_spaces = found(&next.in_spaces, &["C1", "B1 B2"]);
        grown.add(&next.in_spaces, of_spaces);
        grown.add(&next.in_pages, found(&next.in_pages, &["Z1"]));
        assert!(grown.next_level(depth(5)).is_none(), "it is full");
        let all = [
            ("A", 0),
            ("B", 0),
            ("B1", 1),
            ("B2", 1),
            ("C", 0),
            ("C1", 1),
            ("Z", 0),
            ("Z1", 1),
        ];
        assert_eq!(shown(grown), expected(&all));
    }

    #[test]
    fn whatever_is_asked_for_is_there_and_takes_no_room() {
        let mut grown = grown(2);
        for item in [page("One", 2), page("Two", 1), page("Three", 0)] {
            grown.show(item);
        }
        assert_eq!(grown.too_long(), None);
        grown.look_below_all();
        let next = grown.next_level(depth(1)).unwrap();
        grown.add(&next.in_pages, found(&next.in_pages, &["Below"]));
        assert!(grown.next_level(depth(1)).is_none());
        let all = [("One", 0), ("Two", 0), ("Below", 1), ("Three", 0)];
        assert_eq!(shown(grown), expected(&all));
    }

    /// Whoever asks again for what has something below it and shows nothing gets further with every answer.
    #[test]
    fn a_list_is_cut_only_if_no_other_one_has_room() {
        let long = |items: &[TreeItem]| {
            let mut grown = grown(5);
            for item in items {
                grown.show(item.clone());
            }
            grown.too_long()
        };
        let (none, some, much, more) = (page("0", 0), page("5", 5), page("6", 6), page("7", 1000));
        assert_eq!(long(&[]), None);
        assert_eq!(long(std::slice::from_ref(&none)), None);
        assert_eq!(long(&[more.clone(), none.clone(), some]), None);
        assert_eq!(
            long(&[none, more.clone(), much]),
            Some((1, more)),
            "the first one that was asked for"
        );
    }

    #[test]
    fn a_list_that_is_cut_goes_on_behind_the_last_that_is_shown() {
        let (one, two) = (page("One", 0), page("Two", 0));
        let list = listed(&[&one, &two]);
        let behind_one: TreeCursor = list[0].place.clone().into();
        assert_eq!(grown(1).start_with(list.clone(), None), Some(behind_one));
        assert_eq!(grown(2).start_with(list, None), None);
    }

    #[test]
    fn the_rows_of_a_database_are_there_only_if_it_was_asked_for() {
        let tasks = database("Tasks", 1);
        let mut found_there = grown(5);
        found_there.start_with(listed(&[&tasks]), None);
        assert!(found_there.next_level(depth(5)).is_none());

        let mut asked_for = grown(5);
        asked_for.show(tasks.clone());
        asked_for.look_below_all();
        let next = asked_for.next_level(depth(5)).unwrap();
        assert_eq!(next.in_pages.parents, Parents::whole(&[&tasks]));
    }
}
