//! Making pages out of the notes of an import.

use zettel_api::{FileId, FileName, ItemOrdinal, PageTitle, TagId};

use super::ImportJob;
use crate::body::{NewBody, Writer};
use crate::files::{BlobRef, Stored};
use crate::stub::not_built;
use crate::{Db, DbError};

/// A note with everything that its page gets.
#[derive(Debug, Clone)]
pub struct ImportedPage {
    pub ordinal: ItemOrdinal,
    pub title: PageTitle,
    pub body: NewBody,
    pub files: Vec<ImportedFile>,
    pub tags: Vec<TagId>,
    pub outcome: PageOutcome,
}

/// A file whose bytes are stored already.
#[derive(Debug, Clone)]
pub struct ImportedFile {
    /// As the body of the page names it.
    pub id: FileId,
    pub name: FileName,
    pub blob: BlobRef,
    pub stored: Stored,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageOutcome {
    Imported,
    /// Its content could not be read, so the page is empty.
    Failed,
}

impl Db {
    /// Makes these pages with what is on them, each with `import` in `edited_via` (see `editor.rs`), and writes down that they are made, in one transaction. A
    /// note that is no longer pending is left out, so doing it again does nothing. `false`: the import was
    /// cancelled, and nothing is made any more.
    ///
    /// # Errors
    ///
    /// `quota_exceeded`, and what refuses a new page there: whoever started the import may have lost their
    /// access, or the parent is gone. Otherwise fails if a query fails, or `writer` is not the newest.
    pub async fn commit_import_items(
        &self,
        _writer: &Writer,
        _job: &ImportJob,
        _pages: &[ImportedPage],
    ) -> Result<bool, DbError> {
        not_built()
    }

    /// Stores the links between the pages of an import, which need the pages at both ends, and ends it.
    ///
    /// # Errors
    ///
    /// Fails if a query fails, or `writer` is not the newest.
    pub async fn finish_import(&self, _writer: &Writer, _job: &ImportJob) -> Result<(), DbError> {
        not_built()
    }
}
