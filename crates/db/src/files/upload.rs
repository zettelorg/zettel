//! Putting new files on pages.

use zettel_api::{AccessLevel, FileId, FileName, Made, PageId, StoredFile};

use super::check_page;
use super::incoming::{Announced, Incoming, Purpose, check_room, settle};
use super::read::{FileRow, stored_file};
use super::store::{BlobRef, Stored};
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, NamedChange, PageAccess, Refusal, Scope, StepName};

/// A file that is on its way: see [`Incoming`]. It goes to a page, or waits until there is one
/// ([`NoPageYet`](super::NoPageYet)).
#[derive(Debug)]
pub struct Upload<To = OnPage> {
    /// Whoever asked for it.
    pub(super) asked: Scope,
    pub(super) name: FileName,
    pub(super) incoming: Incoming,
    pub(super) to: To,
}

/// The page that an [`Upload`] goes to.
#[derive(Debug)]
pub struct OnPage {
    page: PageId,
    storing: Storing,
}

/// What storing a file is to the request that brings it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Storing {
    /// The change that it asks for.
    TheChange,
    /// A step before that, which goes by this name. `None`: whoever asks has not named the change.
    AStep(Option<StepName>),
}

impl Storing {
    /// In whose name the file is stored.
    pub(super) fn by(self, asked: &Scope) -> Scope {
        match self {
            Self::TheChange => asked.clone(),
            Self::AStep(name) => asked.beforehand().naming(name.map(StepName::as_change)),
        }
    }
}

impl Upload {
    /// The same as a step before the change that the request asks for, such as an edit that shows the file on its page.
    /// So the file does not say that the change was made, and it stays if that is refused. It has a name of its own: a
    /// request that comes twice stores it once, and finds it with [`Db::stored_as_step`].
    #[must_use]
    pub fn before_the_change(self, step: Option<StepName>) -> Self {
        let to = OnPage {
            storing: Storing::AStep(step),
            ..self.to
        };
        Self { to, ..self }
    }
}

impl<To> Upload<To> {
    /// Where its bytes go.
    #[must_use]
    pub fn blob(&self) -> &BlobRef {
        self.incoming.blob()
    }

    /// Sees to it that there is room for `bytes` in all, before the last of them is stored. Only an upload with
    /// [`Announced::Unknown`] can need more than it has.
    ///
    /// # Errors
    ///
    /// [`Refusal::FILE_TOO_LARGE`], [`Refusal::NO_ROOM`] and [`Refusal::UPLOAD_ENDED`]. Otherwise fails if a query fails.
    ///
    /// [`Refusal::FILE_TOO_LARGE`]: crate::Refusal::FILE_TOO_LARGE
    /// [`Refusal::NO_ROOM`]: crate::Refusal::NO_ROOM
    /// [`Refusal::UPLOAD_ENDED`]: crate::Refusal::UPLOAD_ENDED
    pub async fn make_room(&self, bytes: u64) -> Result<(), DbError> {
        let beforehand = self.asked.beforehand();
        let made = self.incoming.make_room(&beforehand, bytes).await;
        made.map_err(only_room)
    }
}

/// Room is no file. If it was taken, it is given back, and nothing was stored for sure.
fn only_room(error: DbError) -> DbError {
    match error {
        DbError::OutcomeUnknown(cause) => DbError::Unavailable(cause),
        other @ (DbError::Unavailable(_)
        | DbError::Constraint { .. }
        | DbError::Refused(_)
        | DbError::RefusedNamed { .. }
        | DbError::Internal(_)) => other,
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

/// The same for files that somebody has just sent, or that were just fetched: they count as what they are from now on, and
/// whether there is room for that is asked here.
pub(super) async fn put_as_they_are(
    tx: &mut WorkspaceTx,
    files: &[NewFile<'_>],
) -> Result<(), DbError> {
    for file in files {
        file.incoming.settle_size(tx, file.stored).await?;
    }
    check_room(tx).await?;
    put_on_pages(tx, files).await
}

impl Db {
    /// Takes room for a file of the size that is announced, or for its beginning. The page is looked at again: whoever sends the file may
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
        announced: impl Into<Announced>,
    ) -> Result<Upload, DbError> {
        let to = OnPage {
            page: page.page_id(),
            storing: Storing::TheChange,
        };
        let look_at = Some(to.page);
        self.open_upload((page.scope(), look_at), name, announced.into(), to)
            .await
    }

    /// Takes the room for an upload of `asked`. Looks at the page that it goes to, if there is one.
    pub(super) async fn open_upload<To>(
        &self,
        (asked, page): (&Scope, Option<PageId>),
        name: FileName,
        announced: Announced,
        to: To,
    ) -> Result<Upload<To>, DbError> {
        // Room is not the file, which may never come.
        let beforehand = asked.beforehand();
        let room = announced.first_room();
        let begun = retry(|| self.open_upload_once((&beforehand, page), room)).await;
        Ok(Upload {
            asked: asked.clone(),
            name,
            incoming: begun.map_err(only_room)?.for_what_is(announced),
            to,
        })
    }

    async fn open_upload_once(
        &self,
        (beforehand, page): (&Scope, Option<PageId>),
        room: u64,
    ) -> Result<Incoming, DbError> {
        let mut tx = self.write_in(beforehand).await?;
        if let Some(page) = page {
            tx.live_page(page, AccessLevel::Edit).await?;
            check_page(&mut tx, page, 1).await?;
        }
        let room = self.take_room(&mut tx, Purpose::File, &[room]).await?;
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
        let OnPage { page, storing } = upload.to;
        let file = NewFile {
            page,
            id: FileId::generate(),
            name: &upload.name,
            incoming: &upload.incoming,
            stored: &stored,
        };
        let by = storing.by(&upload.asked);
        let finished = retry(|| self.put_on_page_once(&by, file)).await;
        match (finished, storing) {
            // The same request came twice, and the other one was faster. The change is still to come, for both.
            (Err(DbError::Refused(Refusal::DONE_ALREADY)), Storing::AStep(Some(name))) => {
                let first = self.stored_before(&upload.asked, page, name.as_change());
                // Files stay as long as their page. That it is done would be wrong: the change is not made.
                Ok(first.await?.ok_or(Refusal::UPLOAD_ENDED)?)
            }
            (finished, _) => finished,
        }
    }

    /// Writes down that the change which `page` was let in for has made this file, for a request that has got the file which
    /// is there under the name of another one. So it is `already_done` if it comes again, like every other change.
    ///
    /// # Errors
    ///
    /// [`Refusal::DONE_ALREADY`] if both are the same request. Otherwise fails if a query fails.
    ///
    /// [`Refusal::DONE_ALREADY`]: crate::Refusal::DONE_ALREADY
    pub async fn made_as_well(&self, page: &PageAccess, file_id: FileId) -> Result<(), DbError> {
        retry(|| self.made_as_well_once(page, file_id)).await
    }

    async fn made_as_well_once(&self, page: &PageAccess, file_id: FileId) -> Result<(), DbError> {
        let mut tx = self.write_in(page.scope()).await?;
        tx.tell_subject(page.page_id().0);
        tx.tell_made(Made::File { file_id });
        tx.commit().await
    }

    /// The file that a request before this one has stored on the page as this step before a change, if there was one: see
    /// [`Upload::before_the_change`].
    ///
    /// # Errors
    ///
    /// [`DbError::OutcomeUnknown`] if that request is still at it. Otherwise fails if a query fails.
    pub async fn stored_as_step(
        &self,
        page: &PageAccess,
        step: StepName,
    ) -> Result<Option<StoredFile>, DbError> {
        self.stored_before(page.scope(), page.page_id(), step.as_change())
            .await
    }

    /// The same for a file that is the change itself. For whoever does not know what became of it: a request that comes twice
    /// is refused as [`Refusal::DONE_ALREADY`].
    ///
    /// # Errors
    ///
    /// As for [`Db::stored_as_step`].
    ///
    /// [`Refusal::DONE_ALREADY`]: crate::Refusal::DONE_ALREADY
    pub async fn stored_as_the_change(
        &self,
        page: &PageAccess,
    ) -> Result<Option<StoredFile>, DbError> {
        let Some(change) = page.scope().change() else {
            return Ok(None);
        };
        self.stored_before(page.scope(), page.page_id(), change)
            .await
    }

    async fn stored_before(
        &self,
        asked: &Scope,
        page: PageId,
        name: NamedChange,
    ) -> Result<Option<StoredFile>, DbError> {
        let made = self.made_by(asked.user_id(), name).await?;
        let Some(Made::File { file_id }) = made else {
            return Ok(None);
        };
        let row: Option<FileRow> = sqlx::query_as(
            "SELECT f.id, f.name, b.media_type, b.size_bytes
               FROM files f JOIN blobs b ON b.workspace_id = $1 AND b.id = f.blob_id
              WHERE f.workspace_id = $1 AND f.page_id = $2 AND f.id = $3 AND b.state = 'ready'",
        )
        .bind(asked.workspace_id().0)
        .bind(page.0)
        .bind(file_id.0)
        .fetch_optional(&self.pool)
        .await?;
        row.map(FileRow::read).transpose()
    }

    /// Puts a file on a page that is there, as a change of its own `by` somebody.
    pub(super) async fn put_on_page_once(
        &self,
        by: &Scope,
        file: NewFile<'_>,
    ) -> Result<StoredFile, DbError> {
        let mut tx = self.write_in(by).await?;
        tx.live_page(file.page, AccessLevel::Edit).await?;
        check_page(&mut tx, file.page, 1).await?;
        put_as_they_are(&mut tx, &[file]).await?;
        let stored = stored_file(
            file.id,
            file.name.clone(),
            file.stored.media,
            file.stored.size,
        )?;
        tx.tell_subject(file.page.0);
        tx.tell_made(Made::File { file_id: file.id });
        tx.commit().await?;
        Ok(stored)
    }
}
