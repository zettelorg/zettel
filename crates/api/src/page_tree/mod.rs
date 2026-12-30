//! The tree for whoever reads it from top to bottom, such as a program: a few levels of it, in the order that
//! people see. What the UI keeps of all pages is in `tree.rs`.

mod cursor;
mod item;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

pub use self::cursor::{SpaceGroup, SpacePlace, TreeCursor, TreeCursorError, TreePlace};
pub use self::item::{PageSpot, TreeItem, TreeItemError, TreeItemId, TreeItemKind, TreeThing};
use crate::blocks::small_number;

small_number! {
    /// How many levels of the tree to show below the first one.
    TreeDepth(u8, "u8"), "the depth of a tree", 1..=5
}

impl Default for TreeDepth {
    fn default() -> Self {
        Self(3)
    }
}

small_number! {
    /// How many items one answer has at most, beside the pages or the space that somebody names.
    TreeLimit(u16, "u16"), "the limit of a tree", 1..=500
}

impl Default for TreeLimit {
    fn default() -> Self {
        Self(300)
    }
}

small_number! {
    /// How many pages are directly below something, of those that its reader can open. 1000 stands for that many or more:
    /// it is more than one answer shows, so whoever compares it with what is shown is never wrong.
    SubpageCount(u16, "u16"), "a number of subpages", 0..=1000
}

/// Some levels of the tree, as a list in the order that people see: each item right before what is below it, and
/// pages in something that the reader cannot open at the end.
///
/// What is directly below an item is there as a whole or not at all, so an item with `subpages` and none of them behind it
/// is one to ask for. The one list that can be cut is the one that `next` goes on with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PageTree {
    pub items: Vec<TreeItem>,
    /// Where a list goes on that is too long for one answer. Send it as `after`; it says by itself which list that is.
    /// `null` if none was cut.
    pub next: Option<TreeCursor>,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    TreeDepth::export_all(config)?;
    TreeLimit::export_all(config)?;
    PageTree::export_all(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A list that is longer than what is counted is never taken for one that fits only if this holds.
    #[test]
    fn a_count_that_stops_is_more_than_an_answer_shows() {
        assert!(SubpageCount::MAX.get() > TreeLimit::MAX.get());
    }

    #[test]
    fn what_is_left_out_is_three_levels_and_300_items() {
        assert_eq!(TreeDepth::default().get(), 3);
        assert_eq!(TreeLimit::default().get(), 300);
        for (depth, is_fine) in [(0, false), (1, true), (5, true), (6, false)] {
            assert_eq!(TreeDepth::try_from(depth).is_ok(), is_fine, "{depth}");
        }
        for (limit, is_fine) in [(0, false), (1, true), (500, true), (501, false)] {
            assert_eq!(TreeLimit::try_from(limit).is_ok(), is_fine, "{limit}");
        }
    }
}
