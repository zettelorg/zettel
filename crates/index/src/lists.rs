//! What somebody can read.

use zettel_api::AccessListId;

/// The access lists of the pages that somebody can read. It has to be complete and no more than that:
/// everything that a search says depends on these pages and on no others.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ReadableLists(Box<[AccessListId]>);

impl ReadableLists {
    pub fn new(lists: impl IntoIterator<Item = AccessListId>) -> Self {
        let mut lists: Vec<_> = lists.into_iter().collect();
        lists.sort_unstable();
        lists.dedup();
        Self(lists.into_boxed_slice())
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = AccessListId> {
        self.0.iter().copied()
    }
}
