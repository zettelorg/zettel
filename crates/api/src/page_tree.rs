//! The tree for whoever reads it from top to bottom, such as a program: a few levels of it, in the order that
//! people see. What the UI keeps of all pages is in `tree.rs`.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::blocks::small_number;
use crate::newtypes::wire_id;
use crate::{Icon, PageId, PageTitle, SpaceId, SpaceName};

wire_id! {
    /// What an item of the tree has as its `id`: that of a page, or of a space if the item is one.
    TreeItemId
}

impl From<SpaceId> for TreeItemId {
    fn from(SpaceId(id): SpaceId) -> Self {
        Self(id)
    }
}

impl From<PageId> for TreeItemId {
    fn from(PageId(id): PageId) -> Self {
        Self(id)
    }
}

small_number! {
    /// How many levels of the tree to show below the first one.
    TreeDepth(u8, "u8"), "the depth of a tree", 1..=5
}

impl Default for TreeDepth {
    fn default() -> Self {
        Self(2)
    }
}

small_number! {
    /// How many items one part of the tree has at most.
    TreeLimit(u16, "u16"), "the limit of a tree", 1..=500
}

impl Default for TreeLimit {
    fn default() -> Self {
        Self(200)
    }
}

small_number! {
    /// How many pages are directly below something, of those that its reader can open. 1000 stands for that many or more:
    /// it is more than one answer shows, so whoever compares it with what is shown is never wrong.
    SubpageCount(u16, "u16"), "a number of subpages", 0..=1000
}

/// One line of the tree.
///
/// `depth` is 0 for the first level, and one more for whatever is below. `subpages` is how many pages are directly
/// below, whether they are shown or not: where it is more than what is shown, ask again with the `id` of the item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TreeItem {
    Space {
        id: SpaceId,
        title: SpaceName,
        icon: Option<Icon>,
        depth: u8,
        subpages: SubpageCount,
    },
    Page {
        id: PageId,
        title: PageTitle,
        icon: Option<Icon>,
        depth: u8,
        subpages: SubpageCount,
        /// Whether it is in something that its reader cannot open. It is on the first level then.
        detached: bool,
    },
    /// A page whose subpages are its rows. They are not in the tree and not counted: `subpages` is 0.
    Database {
        id: PageId,
        title: PageTitle,
        icon: Option<Icon>,
        depth: u8,
        subpages: SubpageCount,
        /// As for a page.
        detached: bool,
    },
}

impl TreeItem {
    #[must_use]
    pub fn id(&self) -> TreeItemId {
        match self {
            Self::Space { id, .. } => (*id).into(),
            Self::Page { id, .. } | Self::Database { id, .. } => (*id).into(),
        }
    }

    #[must_use]
    pub fn title(&self) -> &str {
        match self {
            Self::Space { title, .. } => title.as_str(),
            Self::Page { title, .. } | Self::Database { title, .. } => title.as_str(),
        }
    }

    #[must_use]
    pub fn depth(&self) -> u8 {
        match self {
            Self::Space { depth, .. } | Self::Page { depth, .. } | Self::Database { depth, .. } => {
                *depth
            }
        }
    }

    #[must_use]
    pub fn subpages(&self) -> SubpageCount {
        match self {
            Self::Space { subpages, .. }
            | Self::Page { subpages, .. }
            | Self::Database { subpages, .. } => *subpages,
        }
    }

    /// Whether it is a page in something that its reader cannot open.
    #[must_use]
    pub fn is_detached(&self) -> bool {
        match self {
            Self::Space { .. } => false,
            Self::Page { detached, .. } | Self::Database { detached, .. } => *detached,
        }
    }
}

/// Some levels of the tree, as a list in the order that people see: each item right before what is below it, and
/// pages in something that the reader cannot open at the end.
///
/// The levels are filled one after the other until the limit is reached. So what is missing is always deeper than, or
/// behind, what is there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct PageTree {
    pub items: Vec<TreeItem>,
    /// Where the list goes on that was asked for: the spaces, or what is directly in the space or below the page.
    /// Send it as `after`. `null` when all of that is here. What is missing further down is told by `subpages`.
    pub next: Option<TreeItemId>,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    TreeDepth::export_all(config)?;
    TreeLimit::export_all(config)?;
    PageTree::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Whoever asks on where `subpages` is more than what is shown finds all there is only if this holds.
    #[test]
    fn a_count_that_stops_is_more_than_an_answer_shows() {
        assert!(SubpageCount::MAX.get() > TreeLimit::MAX.get());
    }

    #[test]
    fn an_item_is_flat_and_says_what_it_is() {
        let (space, page) = (SpaceId::generate(), PageId::generate());
        let items = json!([
            { "kind": "space", "id": space, "title": "Family", "icon": null, "depth": 0, "subpages": 1 },
            { "kind": "page", "id": page, "title": "", "icon": "🌳", "depth": 1, "subpages": 1000, "detached": false },
            { "kind": "database", "id": page, "title": "Tasks", "icon": null, "depth": 0, "subpages": 0,
              "detached": true },
        ]);
        let tree = json!({ "items": items, "next": page });
        let read: PageTree = serde_json::from_value(tree.clone()).unwrap();
        assert_eq!(serde_json::to_value(&read).unwrap(), tree);
        let ids: Vec<_> = read.items.iter().map(TreeItem::id).collect();
        assert_eq!(ids, [space.into(), page.into(), page.into()]);
        assert_eq!(read.next, Some(page.into()));
        let detached: Vec<_> = read.items.iter().map(TreeItem::is_detached).collect();
        assert_eq!(detached, [false, false, true]);
    }

    #[test]
    fn what_is_left_out_is_two_levels_and_200_items() {
        assert_eq!(TreeDepth::default().get(), 2);
        assert_eq!(TreeLimit::default().get(), 200);
        for (depth, is_fine) in [(0, false), (1, true), (5, true), (6, false)] {
            assert_eq!(TreeDepth::try_from(depth).is_ok(), is_fine, "{depth}");
        }
        for (limit, is_fine) in [(0, false), (1, true), (500, true), (501, false)] {
            assert_eq!(TreeLimit::try_from(limit).is_ok(), is_fine, "{limit}");
        }
    }
}
