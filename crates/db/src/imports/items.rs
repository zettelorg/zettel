//! The notes of an import, one item each.

use zettel_api::{
    ImportId, ImportItemFilter, ImportItems, ImportReport, ImportSkip, ItemOrdinal, PageId,
};

use super::ImportJob;
use crate::stub::not_built;
use crate::{Db, DbError, Scope};

/// A note as the analysis found it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewItem {
    pub ordinal: ItemOrdinal,
    /// The note's id in the program that it comes from. Another import finds the page by it.
    pub source_id: String,
    pub title: String,
    pub note_type: String,
    /// `None`: directly under the root page of the import.
    pub parent: Option<ItemOrdinal>,
    pub state: NewItemState,
    /// The note as the export describes it, as JSON.
    pub raw: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewItemState {
    /// It becomes this page. The id is chosen now, so that links can lead to pages that are still to come.
    Pending {
        page: PageId,
    },
    Skipped(ImportSkip),
    /// A further place of another note.
    CloneOf(ItemOrdinal),
}

/// A note that becomes a page next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingItem {
    pub ordinal: ItemOrdinal,
    pub source_id: String,
    pub page: PageId,
    /// The page that it goes under, which is there: parents come first.
    pub parent: PageId,
}

impl Db {
    /// The items of one of the caller's imports: the first 500, or those that follow `after`.
    ///
    /// # Errors
    ///
    /// `not_found` as for [`Db::import`]. Otherwise fails if the query fails.
    pub async fn import_items(
        &self,
        _scope: &Scope,
        _import: ImportId,
        _state: Option<ImportItemFilter>,
        _after: Option<ItemOrdinal>,
    ) -> Result<ImportItems, DbError> {
        not_built()
    }

    /// Stores what the analysis found, in the place of what an interrupted one did, and makes the import
    /// ready. `false`: it was cancelled meanwhile.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn store_analysis(
        &self,
        _job: &ImportJob,
        _report: &ImportReport,
        _items: &[NewItem],
    ) -> Result<bool, DbError> {
        not_built()
    }

    /// The next `count` notes of a running import that are no pages yet, in their order. None if it is over
    /// or was cancelled.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn next_import_items(
        &self,
        _job: &ImportJob,
        _count: u16,
    ) -> Result<Vec<PendingItem>, DbError> {
        not_built()
    }
}
