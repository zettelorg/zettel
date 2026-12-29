//! Putting new files on pages.

use zettel_api::{AccessLevel, FileId, FileName, Made, PageId, StoredFile};

use super::check_page;
use super::incoming::{Incoming, Purpose, check_room, settle};
use super::read::stored_file;
use super::store::{BlobRef, Stored};
use crate::write::{WorkspaceTx, retry};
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

/// A file whose bytes are all stored.
#[derive(Debug, Clone, Copy)]
pub(crate) struct NewFile<'a> {
    pub(crate) page: PageId,
    pub(crate) id: FileId,
    pub(crate) name: &'a FileName,
    pub(crate) incoming: &'a Incoming,
    pub(crate) stored: &'a Stored,
}

/// Puts files on pages of the caller. Whether they fit there has been asked before.
pub(crate) async fn put_on_pages(
    tx: &mut WorkspaceTx,
    files: &[NewFile<'_>],
) -> Result<(), DbError> {
    let arrived = files.iter().map(|file| (file.incoming, file.stored));
    settle(tx, &arrived.collect::<Vec<_>>()).await?;
    let scope = tx.scope().clone();
    let sums = files.iter().map(|file| &file.stored.sha256.0[..]);
    sqlx::query(
        "INSERT INTO files (workspace_id, id, page_id, blob_id, name, created_by)
         SELECT $1, new.id, new.page_id, b.id, new.name, $2
           FROM unnest($3::uuid[], $4::uuid[], $5::text[], $6::bytea[])
                  AS new (id, page_id, name, sha256)
          CROSS JOIN LATERAL (
            SELECT it.id FROM blobs it
             WHERE it.workspace_id = $1 AND it.sha256 = new.sha256 AND it.state = 'ready' OFFSET 0) b",
    )
    .bind(scope.workspace_id().0)
    .bind(scope.user_id().0)
    .bind(files.iter().map(|file| file.id.0).collect::<Vec<_>>())
    .bind(files.iter().map(|file| file.page.0).collect::<Vec<_>>())
    .bind(
        files
            .iter()
            .map(|file| file.name.as_str())
            .collect::<Vec<_>>(),
    )
    .bind(sums.collect::<Vec<_>>())
    .execute(tx.conn())
    .await?;
    Ok(())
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
        let live = tx.live_page(page.page_id(), AccessLevel::Edit).await?;
        check_page(&mut tx, page.page_id(), 1).await?;
        // Whoever has to agree is asked before anything is stored, and again when the file is put on the page.
        tx.only_asks();
        tx.tell_writing(live.space_id(), Some(live.page_id()))
            .await?;
        let room = self.take_room(&mut tx, Purpose::File, &[announced]).await?;
        tx.commit().await?;
        let incoming = room.into_iter().next();
        incoming.ok_or_else(|| DbError::Internal(anyhow::anyhow!("no room was taken")))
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
        let live = tx.live_page(upload.page, AccessLevel::Edit).await?;
        check_page(&mut tx, upload.page, 1).await?;
        check_room(&mut tx).await?;
        let id = FileId::generate();
        let file = NewFile {
            page: upload.page,
            id,
            name: &upload.name,
            incoming: &upload.incoming,
            stored,
        };
        put_on_pages(&mut tx, &[file]).await?;
        let file = stored_file(id, upload.name.clone(), stored.media, stored.size)?;
        tx.tell_writing(live.space_id(), Some(live.page_id()))
            .await?;
        tx.tell_subject(upload.page.0);
        tx.tell_made(Made::File { file_id: id });
        tx.commit().await?;
        Ok(file)
    }
}
