//! Putting files on a page that are on another one.

use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{AccessLevel, AccessListId, CopiedFile, FileId, PageId};
use zettel_doc::media::MediaType;

use super::read::stored_file;
use crate::access::chain_cte;
use crate::codec::decode;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, PageAccess, Refusal};

/// A file to copy, and who reads the page that it is on.
#[derive(FromRow)]
struct SourceRow {
    id: Uuid,
    name: String,
    media_type: String,
    size_bytes: i64,
    access_list_id: Uuid,
}

/// Whether the access list `list` is `other` or adds people to it, so that whoever is on `other` is on both.
async fn adds_to(
    tx: &mut WorkspaceTx,
    list: AccessListId,
    other: AccessListId,
) -> Result<bool, DbError> {
    let sql = concat!(
        "WITH RECURSIVE ",
        chain_cte!("$2"),
        "SELECT EXISTS (SELECT 1 FROM chain WHERE id = $3)"
    );
    let found = sqlx::query_scalar(sql)
        .bind(tx.scope().workspace_id().0)
        .bind(list.0)
        .bind(other.0);
    Ok(found.fetch_one(tx.conn()).await?)
}

impl Db {
    /// Puts `files` of the page `from` on the page `to` as well, for whoever reads `from`. The bytes are
    /// shared, so this takes no room.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `edit` on `to`; [`Refusal::NO_PAGE`] if they
    /// cannot read `from` any more; [`Refusal::NO_FILE`] if one of the files is not on `from`, and
    /// [`Refusal::TOKEN_TOO_WEAK`] for a program that may not share, unless whoever is allowed to read `to`
    /// is allowed to read `from` too. Otherwise fails if a query fails.
    pub async fn copy_files(
        &self,
        from: &PageAccess,
        files: &[FileId],
        to: PageId,
    ) -> Result<Vec<CopiedFile>, DbError> {
        retry(|| self.copy_files_once(from, files, to)).await
    }

    async fn copy_files_once(
        &self,
        from: &PageAccess,
        files: &[FileId],
        to: PageId,
    ) -> Result<Vec<CopiedFile>, DbError> {
        let mut tx = self.write_in(from.scope()).await?;
        let to = tx.live_page(to, AccessLevel::Edit).await?;
        tx.reads_page(from.page_id()).await?;
        let workspace = from.scope().workspace_id();
        let asked: Vec<Uuid> = files.iter().map(|file| file.0).collect();
        let sources: Vec<SourceRow> = sqlx::query_as(
            "SELECT f.id, f.name, b.media_type, b.size_bytes, p.access_list_id
               FROM unnest($3::uuid[]) WITH ORDINALITY AS asked (id, place)
               JOIN files f ON f.workspace_id = $1 AND f.id = asked.id AND f.page_id = $2
               JOIN blobs b ON b.workspace_id = $1 AND b.id = f.blob_id AND b.state = 'ready'
               JOIN pages p ON p.workspace_id = $1 AND p.id = f.page_id
              ORDER BY asked.place",
        )
        .bind(workspace.0)
        .bind(from.page_id().0)
        .bind(&asked)
        .fetch_all(tx.conn())
        .await?;
        if sources.len() != asked.len() {
            return Err(Refusal::NO_FILE.into());
        }
        if let Some(source) = sources.first() {
            let from = AccessListId(source.access_list_id);
            if !adds_to(&mut tx, from, to.list().effective()).await? {
                tx.scope().may_share()?;
            }
        }
        let copies: Vec<FileId> = sources.iter().map(|_| FileId::generate()).collect();
        // They stay the work of whoever sent the original: see `room` in `incoming.rs`.
        sqlx::query(
            "INSERT INTO files (workspace_id, id, page_id, blob_id, name, created_by)
             SELECT $1, copy.id, $4, f.blob_id, f.name, f.created_by
               FROM unnest($2::uuid[], $3::uuid[]) AS copy (id, source)
               JOIN files f ON f.workspace_id = $1 AND f.id = copy.source",
        )
        .bind(workspace.0)
        .bind(copies.iter().map(|copy| copy.0).collect::<Vec<_>>())
        .bind(&asked)
        .bind(to.page_id().0)
        .execute(tx.conn())
        .await?;
        let copied = copies.into_iter().zip(sources).map(copied);
        let copied = copied.collect::<Result<_, _>>()?;
        tx.commit().await?;
        Ok(copied)
    }
}

fn copied((copy, source): (FileId, SourceRow)) -> Result<CopiedFile, DbError> {
    let media = MediaType::from_mime(&source.media_type);
    Ok(CopiedFile {
        from: FileId(source.id),
        file: stored_file(
            copy,
            decode(source.name)?,
            media,
            decode(source.size_bytes)?,
        )?,
    })
}
