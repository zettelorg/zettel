//! The files that are on a page.

use zettel_api::{FileId, FileName, StoredFile};
use zettel_doc::media::MediaType;

use super::{BlobRef, Sha256Hash};
use crate::stub::not_built;
use crate::{Db, DbError, PageAccess};

/// A file as it is served.
#[derive(Debug, Clone)]
pub struct FileOnPage {
    pub name: FileName,
    pub media: MediaType,
    pub size: u64,
    pub sha256: Sha256Hash,
    pub blob: BlobRef,
}

impl Db {
    /// The files of a page, oldest first.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn page_files(&self, _page: &PageAccess) -> Result<Vec<StoredFile>, DbError> {
        not_built()
    }

    /// One file of a page.
    ///
    /// # Errors
    ///
    /// `not_found` for a file of another page as well. Otherwise fails if the query fails.
    pub async fn file_on_page(
        &self,
        _page: &PageAccess,
        _file: FileId,
    ) -> Result<FileOnPage, DbError> {
        not_built()
    }
}
