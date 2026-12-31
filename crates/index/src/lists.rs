//! What somebody can read.

use std::sync::Arc;

use zettel_api::AccessListId;

use crate::listed::ListCode;

/// Whether somebody is told what people say about the pages that they can read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Comments {
    Told,
    /// Everything is then as if nobody had ever said a word: a page with comments is stored a second time without them, and
    /// that is the one that is searched. So there is no place that has to remember to leave something out.
    Withheld,
}

/// The access lists of the pages that somebody can read. It has to be complete and no more than that:
/// everything that a search says depends on these pages and on no others.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ReadableLists {
    lists: Box<[AccessListId]>,
    comments: Comments,
}

impl ReadableLists {
    pub fn new(lists: impl IntoIterator<Item = AccessListId>, comments: Comments) -> Self {
        let mut lists: Vec<_> = lists.into_iter().collect();
        lists.sort_unstable();
        lists.dedup();
        Self {
            lists: lists.into_boxed_slice(),
            comments,
        }
    }

    /// What the words of these lists begin with, in order.
    pub(crate) fn codes(&self) -> Arc<[ListCode]> {
        let mut codes: Vec<ListCode> = self.iter().map(ListCode::new).collect();
        codes.sort_unstable();
        codes.dedup();
        codes.into()
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = AccessListId> {
        self.lists.iter().copied()
    }

    pub(crate) fn comments(&self) -> Comments {
        self.comments
    }
}
