//! The order and the structure of pages.
//!
//! This module is public for the same reason as [`crate::access`]: so that what no other module calls
//! yet is not dead code.

mod announce;
mod copies;
mod create;
mod duplicate;
mod edit;
mod facts;
mod imported;
mod locate;
mod locked;
mod moves;
mod order;
mod page_ids;
mod page_tree;
pub(crate) mod part;
mod place;
pub mod position;
mod purge;
mod read;
mod relabel;
mod several;
mod trash;
mod was;
mod way;

pub(crate) use announce::announce_changed;
pub use copies::{CopiedFile, CopiedText, CopyPlan, CopySource};
pub(crate) use create::make_page;
pub use create::{FirstText, MadePage};
pub(crate) use edit::texts;
pub use facts::PageFacts;
pub(crate) use imported::{FoundPages, ImportedPlace, Landed, insert_import_root, insert_imported};
pub use locate::{PageAccess, PagePlace};
pub use locked::{Container, LivePage, LockedSpace, PageInTrash};
pub(crate) use moves::reorder;
pub(crate) use order::{ListInOrder, Other, Place, place};
pub use page_ids::{PageIds, PageIdsError};
pub use page_tree::{TreeFrom, WantedTree};
pub(crate) use read::{NodeRow, linking_part, nodes, read_nodes, read_page, tagged_part};
pub(crate) use relabel::relabel;
pub(crate) use trash::trash_unshared;
pub use way::Way;
pub(crate) use way::{WayRow, way};

#[cfg(test)]
mod stale_tests;
