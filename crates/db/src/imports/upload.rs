//! Taking in the archive of an import.

use tokio::runtime::Handle;
use zettel_api::{FileName, Import, ImportId, ImportProblem, Made, WorkspaceId, WorkspaceRole};

use super::list::import_on;
use super::over::{Fate, Which, end_for_sure};
use crate::files::{BlobRef, Incoming, Purpose, Stored};
use crate::write::retry;
use crate::{Db, DbError, Refusal, Scope};

/// An archive that is on its way. The size that was announced counts for the workspace already.
///
/// When this is dropped before the archive is handed over, the import has failed as `interrupted`, and its room
/// is free again. If the server is killed before that, [`Db::end_interrupted_uploads`] does the same.
#[derive(Debug)]
pub struct ImportUpload {
    db: Db,
    workspace: WorkspaceId,
    import: ImportId,
    incoming: Incoming,
}

impl ImportUpload {
    /// Where its bytes go.
    #[must_use]
    pub fn blob(&self) -> &BlobRef {
        self.incoming.blob()
    }
}

impl Drop for ImportUpload {
    fn drop(&mut self) {
        // Outside of the runtime there is nobody to do it now.
        if Handle::try_current().is_err() {
            return;
        }
        let (db, workspace, import) = (self.db.clone(), self.workspace, self.import);
        self.db.commits.spawn(async move {
            // Finds nothing if the archive was handed over.
            let which = Which {
                workspace,
                import,
                from: &["uploading"],
                taken_by: None,
            };
            end_for_sure(&db, which, Fate::Failed(ImportProblem::Interrupted)).await;
        });
    }
}

impl Db {
    /// Makes room for an archive of `announced` bytes.
    ///
    /// # Errors
    ///
    /// [`Constraint::ImportPrepared`](crate::Constraint::ImportPrepared), [`Refusal::FILE_TOO_LARGE`] and
    /// [`Refusal::NO_ROOM`]. Otherwise fails if a query fails.
    pub async fn begin_import(
        &self,
        scope: &Scope,
        name: &FileName,
        announced: u64,
    ) -> Result<ImportUpload, DbError> {
        let begun = retry(|| self.begin_import_once(scope, name, announced)).await;
        begun.map_err(|error| match error {
            // Nothing has come yet. If the room was taken, it is given back.
            DbError::OutcomeUnknown(cause) => DbError::Unavailable(cause),
            other @ (DbError::Unavailable(_)
            | DbError::Constraint { .. }
            | DbError::Refused(_)
            | DbError::RefusedNamed { .. }
            | DbError::Internal(_)) => other,
        })
    }

    async fn begin_import_once(
        &self,
        scope: &Scope,
        name: &FileName,
        announced: u64,
    ) -> Result<ImportUpload, DbError> {
        let mut tx = self.write_in(&scope.beforehand()).await?;
        tx.require(WorkspaceRole::Member)?;
        let import = ImportId::generate();
        let purpose = Purpose::Archive(import);
        let room = self.take_room(&mut tx, purpose, &[announced]).await?;
        let incoming = room.into_iter().next();
        let incoming =
            incoming.ok_or_else(|| DbError::Internal(anyhow::anyhow!("no room was taken")))?;
        sqlx::query(
            "INSERT INTO imports (workspace_id, id, status, file_name, created_by)
             VALUES ($1, $2, 'uploading', $3, $4)",
        )
        .bind(scope.workspace_id().0)
        .bind(import.0)
        .bind(name.as_str())
        .bind(scope.user_id().0)
        .execute(tx.conn())
        .await?;
        let upload = ImportUpload {
            db: self.clone(),
            workspace: scope.workspace_id(),
            import,
            incoming,
        };
        tx.commit().await?;
        Ok(upload)
    }

    /// Hands an import over to be analysed, once all of its archive is stored.
    ///
    /// # Errors
    ///
    /// [`Refusal::UPLOAD_ENDED`] if it was cancelled meanwhile. Fails if less is stored than was announced, or a
    /// query fails.
    pub async fn finish_import_upload(
        &self,
        scope: &Scope,
        upload: ImportUpload,
        stored: Stored,
    ) -> Result<Import, DbError> {
        upload.incoming.check(&stored).await?;
        let handed_over = retry(|| self.finish_import_upload_once(scope, &upload, &stored)).await?;
        self.imports_due.notify_one();
        Ok(handed_over)
    }

    async fn finish_import_upload_once(
        &self,
        scope: &Scope,
        upload: &ImportUpload,
        stored: &Stored,
    ) -> Result<Import, DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.require(WorkspaceRole::Member)?;
        let handed_over = sqlx::query(
            "WITH archive AS (
               UPDATE blobs SET state = 'archive', sha256 = $4, media_type = $5
                WHERE workspace_id = $1 AND id = $3 AND state = 'uploading' RETURNING id
             ) UPDATE imports i SET status = 'analysing', archive_id = archive.id FROM archive
                WHERE i.workspace_id = $1 AND i.id = $2 AND i.status = 'uploading'",
        )
        .bind(scope.workspace_id().0)
        .bind(upload.import.0)
        .bind(upload.blob().id())
        .bind(stored.sha256.0.as_slice())
        .bind(stored.media.mime())
        .execute(tx.conn())
        .await?;
        if handed_over.rows_affected() == 0 {
            return Err(Refusal::UPLOAD_ENDED.into());
        }
        tx.tell_made(Made::Import {
            import_id: upload.import,
        });
        let import = import_on(tx.conn(), scope, upload.import).await?;
        tx.commit().await?;
        Ok(import)
    }

    /// Ends every upload of an archive that a server before this one was taking in. Call it when nobody else
    /// serves this database any more. Returns how many it were.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn end_interrupted_uploads(&self) -> Result<u64, DbError> {
        // This server takes in others by now.
        let ended: i64 = sqlx::query_scalar(
            "WITH ended AS (
               UPDATE imports SET status = 'failed', problem = $1, finished_at = now()
                WHERE status = 'uploading' AND created_at < (SELECT started_at FROM server_writer)
               RETURNING id
             ), gone AS (
               DELETE FROM blobs WHERE state = 'uploading' AND import_id IN (SELECT id FROM ended)
             ) SELECT count(*) FROM ended",
        )
        .bind(ImportProblem::Interrupted.as_str())
        .fetch_one(&self.pool)
        .await?;
        self.dropped.notify_one();
        Ok(ended.unsigned_abs())
    }
}
