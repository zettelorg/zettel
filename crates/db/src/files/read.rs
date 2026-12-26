//! The files that are on a page.

use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{ApiErrorCode, FileId, FileName, StoredFile};
use zettel_doc::media::MediaType;

use super::store::{BlobRef, BlobStore};
use crate::codec::decode;
use crate::{Db, DbError, PageAccess, Refusal};

impl Refusal {
    /// For a file that does not exist, and for one of another page, whoever can open that one.
    pub const NO_FILE: Self = Self::new(ApiErrorCode::NotFound, "no such file on this page");
}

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
struct FileRow {
    id: Uuid,
    name: String,
    media_type: String,
    size_bytes: i64,
}

#[derive(FromRow)]
struct ServedRow {
    #[sqlx(flatten)]
    file: FileRow,
    blob_id: Uuid,
    kind: String,
}

impl Db {
    /// The files of a page, oldest first.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn page_files(&self, page: &PageAccess) -> Result<Vec<StoredFile>, DbError> {
        let rows: Vec<FileRow> = sqlx::query_as(
            "SELECT f.id, f.name, b.media_type, b.size_bytes
               FROM files f JOIN blobs b ON b.workspace_id = $1 AND b.id = f.blob_id
              WHERE f.workspace_id = $1 AND f.page_id = $2 AND b.state = 'ready'
              ORDER BY f.created_at, f.id",
        )
        .bind(page.scope().workspace_id().0)
        .bind(page.page_id().0)
        .fetch_all(&self.pool)
        .await?;
        let files = rows.into_iter().map(|row| {
            let media = MediaType::from_mime(&row.media_type);
            stored_file(
                FileId(row.id),
                decode(row.name)?,
                media,
                decode(row.size_bytes)?,
            )
        });
        files.collect()
    }

    /// One file of a page.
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
        let row: Option<ServedRow> = sqlx::query_as(
            "SELECT f.id, f.name, f.blob_id, b.media_type, b.size_bytes, s.kind
               FROM files f
               JOIN blobs b ON b.workspace_id = $1 AND b.id = f.blob_id AND b.state = 'ready'
               JOIN blob_stores s ON s.id = b.store_id
              WHERE f.workspace_id = $1 AND f.page_id = $2 AND f.id = $3",
        )
        .bind(workspace.0)
        .bind(page.page_id().0)
        .bind(file.0)
        .fetch_optional(&self.pool)
        .await?;
        let ServedRow {
            file,
            blob_id,
            kind,
        } = row.ok_or(Refusal::NO_FILE)?;
        Ok(FileOnPage {
            id: FileId(file.id),
            name: decode(file.name)?,
            media: MediaType::from_mime(&file.media_type),
            size: decode(file.size_bytes)?,
            blob: BlobRef {
                workspace,
                id: blob_id,
                store: BlobStore::of_kind(&kind, self)?,
            },
        })
    }
}
