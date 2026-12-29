//! The files that are on a page.

use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{AccessLevel, ApiErrorCode, FileId, FileList, FileName, StoredFile, WorkspaceId};
use zettel_doc::media::MediaType;

use super::store::{BlobRef, BlobStore};
use crate::codec::decode;
use crate::previews::life::shown_preview;
use crate::tree::part;
use crate::{Db, DbError, PageAccess, Refusal};

impl Refusal {
    /// For a file that does not exist, and for one of another page, whoever can open that one.
    pub const NO_FILE: Self = Self::new(ApiErrorCode::NotFound, "no such file on this page");
}

/// How many files one part of the list has. The API says so too, at [`FileList`].
const PART: u16 = 500;

/// A file as it is served.
#[derive(Debug, Clone)]
pub struct FileOnPage {
    pub id: FileId,
    pub name: FileName,
    pub media: MediaType,
    pub size: u64,
    pub blob: BlobRef,
}

pub(super) fn stored_file(
    id: FileId,
    name: FileName,
    media: MediaType,
    size: u64,
) -> Result<StoredFile, DbError> {
    Ok(StoredFile {
        id,
        name,
        kind: media.kind(),
        size_bytes: decode(size)?,
    })
}

#[derive(FromRow)]
pub(crate) struct FileRow {
    pub(super) id: Uuid,
    pub(super) name: String,
    pub(super) media_type: String,
    pub(super) size_bytes: i64,
}

impl FileRow {
    pub(crate) fn read(self) -> Result<StoredFile, DbError> {
        let media = MediaType::from_mime(&self.media_type);
        let (name, size) = (decode(self.name)?, decode(self.size_bytes)?);
        stored_file(FileId(self.id), name, media, size)
    }
}

/// A file with the place of its bytes.
#[derive(FromRow)]
pub(crate) struct ServedRow {
    #[sqlx(flatten)]
    file: FileRow,
    blob_id: Uuid,
    kind: String,
}

impl ServedRow {
    pub(crate) fn read(self, workspace: WorkspaceId, db: &Db) -> Result<FileOnPage, DbError> {
        let Self {
            file,
            blob_id,
            kind,
        } = self;
        Ok(FileOnPage {
            id: FileId(file.id),
            name: decode(file.name)?,
            media: MediaType::from_mime(&file.media_type),
            size: decode(file.size_bytes)?,
            blob: BlobRef {
                workspace,
                id: blob_id,
                store: BlobStore::of_kind(&kind, db)?,
            },
        })
    }
}

impl Db {
    /// A part of the files of a page, oldest first, from the one after `after` on.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn page_files(
        &self,
        page: &PageAccess,
        after: Option<FileId>,
    ) -> Result<FileList, DbError> {
        let rows: Vec<FileRow> = sqlx::query_as(
            "SELECT f.id, f.name, b.media_type, b.size_bytes
               FROM files f JOIN blobs b ON b.workspace_id = $1 AND b.id = f.blob_id
              WHERE f.workspace_id = $1 AND f.page_id = $2 AND b.state = 'ready'
                AND ($3::uuid IS NULL OR f.id > $3)
              ORDER BY f.id LIMIT $4",
        )
        .bind(page.scope().workspace_id().0)
        .bind(page.page_id().0)
        .bind(after.map(|file| file.0))
        .bind(part::limit(PART))
        .fetch_all(&self.pool)
        .await?;
        let (rows, next) = part::cut(rows, PART, |row| FileId(row.id));
        let files = rows.into_iter().map(FileRow::read);
        Ok(FileList {
            files: files.collect::<Result<_, _>>()?,
            next,
        })
    }

    /// One file of a page, or the picture of one of its previews that are there. No picture on a server that shows
    /// no stored preview.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_FILE`], for a file of another page as well. Otherwise fails if the query fails.
    pub async fn file_on_page(
        &self,
        page: &PageAccess,
        file: FileId,
    ) -> Result<FileOnPage, DbError> {
        let workspace = page.scope().workspace_id();
        let row: Option<ServedRow> = sqlx::query_as(concat!(
            "SELECT f.id, f.name, f.blob_id, b.media_type, b.size_bytes, s.kind
               FROM (SELECT id, name, blob_id, 'ready' AS state FROM files
                      WHERE workspace_id = $1 AND page_id = $2 AND id = $3
                     UNION ALL
                     (SELECT v.picture_id, 'preview', v.picture_id, 'picture' FROM link_previews v
                       WHERE $4 AND v.workspace_id = $1 AND v.page_id = $2 AND v.picture_id = $3 AND ",
            shown_preview!("v"),
            " LIMIT 1)) f
               JOIN blobs b ON b.workspace_id = $1 AND b.id = f.blob_id AND b.state = f.state
               JOIN blob_stores s ON s.id = b.store_id"
        ))
        .bind(workspace.0)
        .bind(page.page_id().0)
        .bind(file.0)
        .bind(self.stored_previews.are_given())
        .fetch_optional(&self.pool)
        .await?;
        row.ok_or(Refusal::NO_FILE)?.read(workspace, self)
    }

    /// Whether what somebody downloads is still theirs to read: they are signed in, are a member, and can open
    /// the page, which has the file. For a download that has been going on for a while.
    ///
    /// # Errors
    ///
    /// As whatever refuses it: [`Refusal::SIGN_IN_FIRST`], [`Refusal::NO_WORKSPACE`], [`Refusal::NO_PAGE`]
    /// or [`Refusal::NO_FILE`]. Otherwise fails if a query fails.
    pub async fn is_still_readable(&self, page: &PageAccess, file: FileId) -> Result<(), DbError> {
        let scope = self.enter_again(page.scope()).await?;
        let page = self.page_access(&scope, page.page_id(), AccessLevel::View);
        self.file_on_page(&page.await?, file).await.map(drop)
    }
}
