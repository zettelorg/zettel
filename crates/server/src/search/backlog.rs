//! What an index does not have yet.

use std::collections::HashMap;

use zettel_api::{AccessListId, PageId};

/// A page, and the list that it is on. `None`: it is gone, and only has to be taken out.
pub(super) type Listed = (PageId, Option<AccessListId>);

/// Pages to read, the last one first.
#[derive(Debug, Default)]
pub(super) struct Backlog {
    pages: Vec<Listed>,
    /// How many of them are on each list. Whoever can read none of these lists misses nothing.
    lists: HashMap<AccessListId, usize>,
}

impl Backlog {
    pub(super) fn len(&self) -> usize {
        self.pages.len()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }

    /// The lists on which something is missing.
    pub(super) fn lists(&self) -> impl Iterator<Item = AccessListId> {
        self.lists.keys().copied()
    }

    /// Takes the next pages, `count` of them at most.
    pub(super) fn take(&mut self, count: usize) -> Vec<Listed> {
        let taken = self.pages.split_off(self.pages.len().saturating_sub(count));
        for list in taken.iter().filter_map(|(_, list)| *list) {
            if let Some(left) = self.lists.get_mut(&list) {
                *left -= 1;
                if *left == 0 {
                    self.lists.remove(&list);
                }
            }
        }
        taken
    }
}

impl Extend<Listed> for Backlog {
    fn extend<T: IntoIterator<Item = Listed>>(&mut self, pages: T) {
        let lists = &mut self.lists;
        self.pages.extend(pages.into_iter().inspect(|(_, list)| {
            if let Some(list) = list {
                *lists.entry(*list).or_default() += 1;
            }
        }));
    }
}

impl FromIterator<Listed> for Backlog {
    fn from_iter<T: IntoIterator<Item = Listed>>(pages: T) -> Self {
        let mut backlog = Self::default();
        backlog.extend(pages);
        backlog
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_knows_the_lists_of_what_is_left() {
        let [one, other] = [AccessListId::generate(), AccessListId::generate()];
        let page = |list| (PageId::generate(), list);
        let pages = [
            page(Some(one)),
            page(None),
            page(Some(other)),
            page(Some(one)),
        ];
        let mut backlog: Backlog = pages.into_iter().collect();
        let lists = |backlog: &Backlog| {
            let mut lists: Vec<_> = backlog.lists().collect();
            lists.sort_unstable();
            lists
        };
        let mut both = [one, other];
        both.sort_unstable();
        assert_eq!(lists(&backlog), both);
        assert_eq!(backlog.take(2), pages[2..]);
        assert_eq!((lists(&backlog), backlog.len()), (vec![one], 2));
        assert_eq!(backlog.take(9), pages[..2]);
        assert!(backlog.is_empty() && lists(&backlog).is_empty());
    }
}
