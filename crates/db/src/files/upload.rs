//! Putting new files on pages.

use zettel_api::{AccessLevel, FileId, FileName, Made, PageId, StoredFile};

use super::check_page;
use super::incoming::{Incoming, check_room};
use super::read::stored_file;
use super::store::{BlobRef, Stored};
use crate::write::retry;
use crate::{Db, DbError, PageAccess, Scope};

/// A file that is on its way to a page: see [`Incoming`].
#[derive(Debug)]
pub struct Upload {
    scope: Scope,
    page: PageId,
    name: FileName,
    incoming: Incoming,
}

impl Upload {
    /// Where its bytes go.
    #[must_use]
    pub fn blob(&self) -> &BlobRef {
        self.incoming.blob()
    }
}

impl Db {
    /// Takes room for a file of `announced` bytes. The page is looked at again: whoever sends the file may
    /// have waited for their turn.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `edit`, [`Refusal::PAGE_IS_FULL`],
    /// [`Refusal::FILE_TOO_LARGE`] and [`Refusal::NO_ROOM`]. Otherwise fails if a query fails.
    ///
    /// [`Refusal::PAGE_IS_FULL`]: crate::Refusal::PAGE_IS_FULL
    /// [`Refusal::FILE_TOO_LARGE`]: crate::Refusal::FILE_TOO_LARGE
    /// [`Refusal::NO_ROOM`]: crate::Refusal::NO_ROOM
    pub async fn begin_upload(
        &self,
        page: &PageAccess,
        name: FileName,
        announced: u64,
    ) -> Result<Upload, DbError> {
        let begun = retry(|| self.begin_upload_once(page, announced)).await;
        let incoming = begun.map_err(|error| match error {
            // Room is no file. If it was taken, it is given back, and nothing was stored for sure.
            DbError::OutcomeUnknown(cause) => DbError::Unavailable(cause),
            other @ (DbError::Unavailable(_)
            | DbError::Constraint { .. }
            | DbError::Refused(_)
            | DbError::Internal(_)) => other,
        })?;
        Ok(Upload {
            scope: page.scope().clone(),
            page: page.page_id(),
            name,
            incoming,
        })
    }

    async fn begin_upload_once(
        &self,
        page: &PageAccess,
        announced: u64,
    ) -> Result<Incoming, DbError> {
        // Room is not the file, which may never come.
        let mut tx = self.write_in(&page.scope().beforehand()).await?;
        tx.live_page(page.page_id(), AccessLevel::Edit).await?;
        check_page(&mut tx, page.page_id(), 1).await?;
        let incoming = self.take_room(&mut tx, announced).await?;
        tx.commit().await?;
        Ok(incoming)
    }

    /// Puts the file on its page once all of it is stored. Access and room are looked at again, because a
    /// large file takes its time. If the workspace has the same bytes already, those are used, which the
    /// caller cannot tell.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `edit`, [`Refusal::PAGE_IS_FULL`],
    /// [`Refusal::NO_ROOM`] and [`Refusal::UPLOAD_ENDED`]. Fails if less is stored than was announced, or a
    /// query fails.
    ///
    /// [`Refusal::PAGE_IS_FULL`]: crate::Refusal::PAGE_IS_FULL
    /// [`Refusal::UPLOAD_ENDED`]: crate::Refusal::UPLOAD_ENDED
    /// [`Refusal::NO_ROOM`]: crate::Refusal::NO_ROOM
    pub async fn finish_upload(
        &self,
        upload: Upload,
        stored: Stored,
    ) -> Result<StoredFile, DbError> {
        // Before the lock: nobody else can change it.
        upload.incoming.check(&stored).await?;
        retry(|| self.finish_upload_once(&upload, &stored)).await
    }

    async fn finish_upload_once(
        &self,
        upload: &Upload,
        stored: &Stored,
    ) -> Result<StoredFile, DbError> {
        let mut tx = self.write_in(&upload.scope).await?;
        tx.live_page(upload.page, AccessLevel::Edit).await?;
        check_page(&mut tx, upload.page, 1).await?;
        check_room(&mut tx).await?;
        upload.incoming.settle(&mut tx, stored).await?;
        let id = FileId::generate();
        sqlx::query(
            "INSERT INTO files (workspace_id, id, page_id, blob_id, name, created_by)
             SELECT $1, $2, $3, id, $4, $5 FROM blobs
              WHERE workspace_id = $1 AND sha256 = $6 AND state = 'ready'",
        )
        .bind(upload.scope.workspace_id().0)
        .bind(id.0)
        .bind(upload.page.0)
        .bind(upload.name.as_str())
        .bind(upload.scope.user_id().0)
        .bind(stored.sha256.0.as_slice())
        .execute(tx.conn())
        .await?;
        let file = stored_file(id, upload.name.clone(), stored.media, stored.size)?;
        tx.tell_subject(upload.page.0);
        tx.tell_made(Made::File { file_id: id });
        tx.commit().await?;
        Ok(file)
    }
}
