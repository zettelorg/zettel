//! Putting files on pages.

use zettel_api::{CopiedFile, FileId, FileName, PageId, StoredFile};

use super::{BlobRef, Stored};
use crate::stub::not_built;
use crate::{Db, DbError, PageAccess, Scope};

/// A file that is on its way. The size that was announced counts for the workspace already.
#[derive(Debug, Clone)]
pub struct Upload {
    pub blob: BlobRef,
    pub page: PageId,
    pub name: FileName,
    /// More than this must not come.
    pub announced: u64,
}

impl Db {
    /// Makes room for a file of `announced` bytes.
    ///
    /// # Errors
    ///
    /// `payload_too_large` and `quota_exceeded`. Otherwise fails if a query fails.
    pub async fn begin_upload(
        &self,
        _page: &PageAccess,
        _name: FileName,
        _announced: u64,
    ) -> Result<Upload, DbError> {
        not_built()
    }

    /// Puts the file on its page once all of it is stored. Access and room are looked at again, because a
    /// large file takes its time. If the workspace has the same bytes already, those are used.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `edit`, and `quota_exceeded`. Otherwise fails
    /// if a query fails.
    pub async fn finish_upload(
        &self,
        _scope: &Scope,
        _upload: Upload,
        _stored: Stored,
    ) -> Result<StoredFile, DbError> {
        not_built()
    }

    /// Puts files of the page `from` on the page `to` as well. The bytes are shared, so this takes no room.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `edit` on `to`; `not_found` if one of the files
    /// is not on `from`, and `forbidden` for a program that may not share, if the two pages have different
    /// readers. Otherwise fails if a query fails.
    pub async fn copy_files(
        &self,
        _scope: &Scope,
        _to: PageId,
        _from: &PageAccess,
        _files: &[FileId],
    ) -> Result<Vec<CopiedFile>, DbError> {
        not_built()
    }
}
