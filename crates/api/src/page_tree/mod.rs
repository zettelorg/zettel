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
use crate::parts::wire_list;

small_number! {
    /// How many levels of the tree to show below the first one.
    TreeDepth(u8, "u8"), "the depth of a tree", 1..=5
}

impl TreeDepth {
    /// For whoever says no depth and asks about everything: each space with the pages at its top. That is the first look, and
    /// it has to stay small.
    pub const OF_EVERYTHING: Self = Self(1);

    /// The same for whoever asks about a space or some pages.
    pub const OF_A_PLACE: Self = Self(2);
}

small_number! {
    /// How many pages are directly below something, of those that its reader can open. 1000 stands for that many or more:
    /// it is more than one answer shows, so whoever compares it with what is shown is never wrong.
    SubpageCount(u16, "u16"), "a number of subpages", 0..=1000
}

wire_list! {
    /// Some levels of the tree, as a list in the order that people see: each item right before what is below it, and
    /// pages in something that the reader cannot open at the end.
    ///
    /// What is directly below an item is there as a whole or not at all, so an item with `subpages` and none of them behind it
    /// is one to ask for. The one list that can be cut is the one that `next` goes on with: it says by itself which list that
    /// is, and is `null` if none was cut.
    PageTree of TreeItem, after TreeCursor, at most 500, else 300
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    TreeDepth::export_all(config)?;
    PageTree::export_all(config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Limit;

    /// A list that is longer than what is counted is never taken for one that fits only if this holds.
    #[test]
    fn a_count_that_stops_is_more_than_an_answer_shows() {
        assert!(SubpageCount::MAX.get() > Limit::<PageTree>::MOST.get());
    }

    #[test]
    fn a_part_has_300_items_if_nobody_says_how_many_and_a_depth_has_bounds() {
        assert_eq!(Limit::<PageTree>::USUAL.get(), 300);
        for (depth, is_fine) in [(0, false), (1, true), (5, true), (6, false)] {
            assert_eq!(TreeDepth::try_from(depth).is_ok(), is_fine, "{depth}");
        }
    }
}
