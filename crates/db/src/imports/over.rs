//! The end of an import, whichever way it comes to it. Its archive goes with it.

use std::time::Duration;

use sqlx::{FromRow, PgConnection};
use uuid::Uuid;
use zettel_api::{ImportId, ImportOutcome, ImportProblem, WorkspaceId, WorkspaceRole};

use super::{ImportJob, Progress};
use crate::once::Unnamed;
use crate::steps::{in_time, statement};
use crate::write::retry;
use crate::{Db, DbError, Refusal, Scope};

/// How long a report waits for somebody to act on it.
pub(super) const WAITS: Duration = Duration::from_hours(7 * 24);

/// The states of an import that is not over.
pub(super) const NOT_OVER: [&str; 4] = ["uploading", "analysing", "ready", "importing"];

/// How long to wait for a database that is gone.
const TRY_AGAIN: Duration = Duration::from_secs(1);

/// In which way it ends.
#[derive(Debug, Clone, Copy)]
pub(super) enum Fate<'a> {
    Done(&'a ImportOutcome),
    Failed(ImportProblem),
    Cancelled,
}

#[derive(FromRow)]
struct Ended {
    archive_id: Option<Uuid>,
    root_page_id: Option<Uuid>,
}

/// Which import, and in which of its states. Another one stays as it is.
#[derive(Debug, Clone, Copy)]
pub(super) struct Which<'a> {
    pub(super) workspace: WorkspaceId,
    pub(super) import: ImportId,
    pub(super) from: &'a [&'a str],
    /// Only while this server has it.
    pub(super) taken_by: Option<Uuid>,
}

impl ImportJob {
    /// Ends an import that is where it was when this server claimed it.
    async fn end(&self, db: &Db, fate: Fate<'_>) -> Result<Progress, DbError> {
        let Some(status) = self.stage.status() else {
            // It is over, and what was still to be done for it is given up.
            return db.leave_it_at_that(self).await;
        };
        let which = Which {
            workspace: self.workspace,
            import: self.import,
            from: &[status],
            taken_by: Some(self.taken_by),
        };
        db.end_import(which, fate).await
    }
}

pub(super) async fn end(
    conn: &mut PgConnection,
    which: Which<'_>,
    fate: Fate<'_>,
) -> Result<Progress, DbError> {
    let Which {
        workspace,
        import,
        from,
        taken_by,
    } = which;
    let (status, problem, outcome) = match fate {
        Fate::Done(outcome) => ("done", None, Some(outcome)),
        Fate::Failed(problem) => ("failed", Some(problem), None),
        Fate::Cancelled => ("cancelled", None, None),
    };
    let outcome = outcome.map(serde_json::to_string).transpose();
    let ended: Option<Ended> = sqlx::query_as(
        "UPDATE imports SET status = $4, problem = $5, outcome = $6::jsonb, finished_at = now(),
                archive_id = NULL, links_due = CASE WHEN $4 <> 'done' AND root_page_id IS NOT NULL THEN 1 ELSE 0 END, tries = 0,
                record_bytes = CASE WHEN root_page_id IS NOT NULL THEN record_bytes ELSE 0 END,
                made = CASE WHEN $4 <> 'done' AND root_page_id IS NOT NULL THEN (
                  SELECT count(*) FROM import_items
                   WHERE workspace_id = $1 AND import_id = $2 AND state IN ('imported', 'failed')) END
          WHERE workspace_id = $1 AND id = $2 AND status = ANY($3) AND ($7::uuid IS NULL OR taken_by = $7)
         RETURNING old.archive_id, root_page_id",
    )
    .bind(workspace.0)
    .bind(import.0)
    .bind(from)
    .bind(status)
    .bind(problem.map(ImportProblem::as_str))
    .bind(outcome.map_err(|error| DbError::Internal(error.into()))?)
    .bind(taken_by)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(ended) = ended else {
        return Ok(Progress::Over);
    };
    sqlx::query(
        "DELETE FROM blobs WHERE workspace_id = $1
            AND ((id = $2 AND state = 'archive') OR (import_id = $3 AND state = 'uploading'))",
    )
    .bind(workspace.0)
    .bind(ended.archive_id)
    .bind(import.0)
    .execute(&mut *conn)
    .await?;
    if ended.root_page_id.is_none() {
        // Nothing has become of the notes, so nobody has to know of them any more.
        sqlx::query("DELETE FROM import_items WHERE workspace_id = $1 AND import_id = $2")
            .bind(workspace.0)
            .bind(import.0)
            .execute(conn)
            .await?;
    } else {
        // Pages of an earlier one that did not come to its end may name some that this has made, whosever it was.
        sqlx::query(
            "UPDATE imports o SET links_due = o.links_due + 1
              WHERE o.workspace_id = $1 AND o.id <> $2
                AND o.status IN ('failed', 'cancelled')
                AND EXISTS (SELECT 1 FROM import_items n
                             WHERE n.workspace_id = $1 AND n.import_id = o.id AND (n.links_ahead <> '{}' OR n.values_ahead <> '[]'))",
        )
        .bind(workspace.0)
        .bind(import.0)
        .execute(conn)
        .await?;
    }
    Ok(Progress::Stored)
}

/// Ends an import for which nobody waits, and tries until the database is back: otherwise its owner could not
/// begin another one.
pub(super) async fn end_for_sure(db: &Db, which: Which<'_>, fate: Fate<'_>) {
    loop {
        match in_time(db.end_import(which, fate)).await {
            Ok(_) => return,
            // Until the server stops.
            Err(DbError::Unavailable(_)) if !db.commits.is_closed() => {
                tokio::time::sleep(TRY_AGAIN).await;
            }
            Err(error) => {
                tracing::warn!(?error, "an import that broke off is left to the next start");
                return;
            }
        }
    }
}

impl Db {
    async fn end_import(&self, which: Which<'_>, fate: Fate<'_>) -> Result<Progress, DbError> {
        let ended = retry(|| async {
            let mut tx = match self
                .write_as_invitee(which.workspace, Unnamed::Machine)
                .await
            {
                Err(DbError::Refused(Refusal::NO_WORKSPACE)) => return Ok(Progress::Over),
                tx => tx?,
            };
            let ended = end(tx.conn(), which, fate).await?;
            tx.commit().await?;
            Ok(ended)
        });
        let ended = ended.await?;
        self.dropped.notify_one();
        self.imports_due.notify_one();
        Ok(ended)
    }

    /// Cancels an import. The pages that it has made stay. One that is over stays as it is.
    ///
    /// # Errors
    ///
    /// `not_found` as for [`Db::import`]. Otherwise fails if a query fails.
    pub async fn cancel_import(&self, scope: &Scope, import: ImportId) -> Result<(), DbError> {
        retry(|| self.cancel_import_once(scope, import)).await?;
        self.dropped.notify_one();
        self.imports_due.notify_one();
        Ok(())
    }

    async fn cancel_import_once(&self, scope: &Scope, import: ImportId) -> Result<(), DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.require(WorkspaceRole::Member)?;
        let is_there: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM imports
                             WHERE workspace_id = $1 AND id = $2 AND (created_by = $3 OR $4))",
        )
        .bind(scope.workspace_id().0)
        .bind(import.0)
        .bind(scope.user_id().0)
        .bind(tx.scope().acting_role() >= WorkspaceRole::Admin)
        .fetch_one(tx.conn())
        .await?;
        if !is_there {
            return Err(Refusal::NO_IMPORT.into());
        }
        let which = Which {
            workspace: scope.workspace_id(),
            import,
            from: &NOT_OVER,
            taken_by: None,
        };
        // One that is over is cancelled as much as it can be.
        let _over = end(tx.conn(), which, Fate::Cancelled).await?;
        tx.commit().await
    }

    /// Ends an import that cannot go on, and lets go of its archive.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn fail_import(
        &self,
        job: &ImportJob,
        problem: ImportProblem,
    ) -> Result<Progress, DbError> {
        job.end(self, Fate::Failed(problem)).await
    }

    /// Ends a running import that has made all its pages.
    pub(super) async fn end_as_done(
        &self,
        job: &ImportJob,
        outcome: &ImportOutcome,
    ) -> Result<Progress, DbError> {
        job.end(self, Fate::Done(outcome)).await
    }

    /// Drops the reports that nobody has acted on for seven days, and returns how many it were.
    pub(crate) async fn drop_old_reports(&self) -> Result<u64, DbError> {
        let dropped = sqlx::query(
            "WITH old AS (
               SELECT workspace_id, id FROM imports
                WHERE status = 'ready' AND ready_at < now() - make_interval(secs => $1)
                  FOR UPDATE SKIP LOCKED
             ), dropped AS (
               DELETE FROM imports i USING old WHERE i.workspace_id = old.workspace_id AND i.id = old.id
               RETURNING i.workspace_id, i.archive_id
             ) DELETE FROM blobs b USING dropped
                WHERE b.workspace_id = dropped.workspace_id AND b.id = dropped.archive_id",
        )
        .bind(WAITS.as_secs_f64());
        Ok(statement(dropped.execute(&self.pool))
            .await?
            .rows_affected())
    }
}
