//! What is kept of an export with its import: each note as Trilium describes it, with the labels, relations and all
//! else that a page cannot show yet, and what the warnings of the report are about. It counts for the workspace until somebody deletes it.
//!
//! The small part of the record stays for good: which note became which page. So another import of the same export
//! finds the pages all the same, and brings this along again.

use uuid::Uuid;
use zettel_api::{ApiErrorCode, ImportId, UserId, WorkspaceRole};

use super::over::{Fate, NOT_OVER, Which, end};
use super::{ImportJob, Progress};
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Refusal, Scope};

/// How many notes lose it in one step.
const AT_ONCE: i64 = 2_000;

impl Refusal {
    pub const IMPORT_NOT_OVER: Self = Self::new(
        ApiErrorCode::Conflict,
        "this import is not over, and still needs what is kept of its export",
    );
}

/// Ends the imports of somebody whose account was deleted, and deletes what is kept of their exports, as
/// [`Db::delete_import_record`] does: pieces of private notes, which nobody else may read. The pages that were made stay. The
/// caller tells the worker of imports after its commit.
pub(crate) async fn give_up_imports(tx: &mut WorkspaceTx, user: UserId) -> Result<(), DbError> {
    let workspace = tx.scope().workspace_id();
    let under_way: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM imports WHERE workspace_id = $1 AND created_by = $2 AND status = ANY($3)",
    )
    .bind(workspace.0)
    .bind(user.0)
    .bind(NOT_OVER)
    .fetch_all(tx.conn())
    .await?;
    for import in under_way.into_iter().map(ImportId) {
        let which = Which {
            workspace,
            import,
            from: &NOT_OVER,
            taken_by: None,
        };
        // Its server may have ended it at this moment, which is as good.
        let _over = end(tx.conn(), which, Fate::Cancelled).await?;
    }
    sqlx::query(
        "UPDATE imports SET record_bytes = 0, raw_goes = TRUE
          WHERE workspace_id = $1 AND created_by = $2 AND root_page_id IS NOT NULL",
    )
    .bind(workspace.0)
    .bind(user.0)
    .execute(tx.conn())
    .await?;
    Ok(())
}

impl Db {
    /// Deletes what is kept of the export with an import that is over. It counts for nothing from now on, and its rows
    /// go in steps.
    ///
    /// # Errors
    ///
    /// `not_found` as for [`Db::import`], and [`Refusal::IMPORT_NOT_OVER`]. Otherwise fails if a query fails.
    pub async fn delete_import_record(
        &self,
        scope: &Scope,
        import: ImportId,
    ) -> Result<(), DbError> {
        retry(|| self.delete_import_record_once(scope, import)).await?;
        self.imports_due.notify_one();
        Ok(())
    }

    async fn delete_import_record_once(
        &self,
        scope: &Scope,
        import: ImportId,
    ) -> Result<(), DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.require(WorkspaceRole::Member)?;
        let is_over: Option<bool> = sqlx::query_scalar(
            "UPDATE imports i SET record_bytes = CASE WHEN is_over THEN 0 ELSE i.record_bytes END,
                    raw_goes = i.raw_goes OR is_over
               FROM (SELECT workspace_id, id, status IN ('done', 'failed', 'cancelled') AS is_over FROM imports) o
              WHERE i.workspace_id = $1 AND i.id = $2 AND (i.created_by = $3 OR $4)
                AND o.workspace_id = i.workspace_id AND o.id = i.id RETURNING is_over",
        )
        .bind(scope.workspace_id().0)
        .bind(import.0)
        .bind(scope.user_id().0)
        .bind(tx.scope().acting_role() >= WorkspaceRole::Admin)
        .fetch_optional(tx.conn())
        .await?;
        if !is_over.ok_or(Refusal::NO_IMPORT)? {
            return Err(Refusal::IMPORT_NOT_OVER.into());
        }
        tx.commit().await
    }

    /// Removes some of what somebody has deleted. [`Progress::Over`] when nothing of it is left.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn clear_import_record(&self, job: &ImportJob) -> Result<Progress, DbError> {
        let cleared = sqlx::query(
            "UPDATE import_items SET raw = NULL, details = '[]'
              WHERE workspace_id = $1 AND import_id = $2 AND ordinal = ANY(ARRAY(
                SELECT ordinal FROM import_items
                 WHERE workspace_id = $1 AND import_id = $2 AND (raw IS NOT NULL OR details <> '[]') LIMIT $3))",
        );
        let cleared = cleared.bind(job.workspace.0).bind(job.import.0);
        let cleared = cleared.bind(AT_ONCE).execute(&self.pool).await?;
        if cleared.rows_affected() == AT_ONCE.unsigned_abs() {
            return Ok(Progress::Stored);
        }
        // Whether that worked says only that another server goes on with it.
        let _left = self.leave_it_at_that(job).await?;
        Ok(Progress::Over)
    }
}
