//! Workspaces.

use sqlx::PgConnection;
use zettel_api::{
    ApiErrorCode, UserId, WorkspaceId, WorkspaceName, WorkspaceRole, WorkspaceSlug,
    WorkspaceSummary,
};

use crate::approval::Named;
use crate::codec::decode;
use crate::write::retry;
use crate::{Actor, Db, DbError, InstanceAudit, Refusal, Scope, WorkspaceAudit, WorkspaceSignal};

/// The workspace as the member behind `scope` sees it.
pub(super) async fn summary(
    conn: &mut PgConnection,
    scope: &Scope,
) -> Result<WorkspaceSummary, DbError> {
    let row: Option<(String, String)> =
        sqlx::query_as("SELECT name, slug FROM workspaces WHERE id = $1 AND deleted_at IS NULL")
            .bind(scope.workspace_id().0)
            .fetch_optional(conn)
            .await?;
    let (name, slug) = row.ok_or(Refusal::NO_WORKSPACE)?;
    Ok(WorkspaceSummary {
        id: scope.workspace_id(),
        name: decode(name)?,
        slug: decode(slug)?,
        role: scope.shown_role(),
    })
}

/// The pages of a workspace, in the trash or not. Those that were deleted before are none any more, also while they
/// are being removed.
async fn count_pages(conn: &mut PgConnection, workspace: WorkspaceId) -> Result<i64, DbError> {
    let sql = "SELECT count(*) FROM pages p
                 JOIN access_lists l ON l.workspace_id = p.workspace_id AND l.id = p.access_list_id
                WHERE p.workspace_id = $1 AND l.deleted_at IS NULL";
    Ok(sqlx::query_scalar(sql)
        .bind(workspace.0)
        .fetch_one(conn)
        .await?)
}

/// Marks the workspace as deleted, puts everybody out of it and writes that down for the server, in the name of `by`.
/// The caller holds its lock, has found out that `by` may do this, and announces it.
pub(super) async fn end_workspace(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
    confirm: &WorkspaceSlug,
    by: UserId,
) -> Result<(), DbError> {
    let (name, slug): (String, String) =
        sqlx::query_as("SELECT name, slug FROM workspaces WHERE id = $1")
            .bind(workspace.0)
            .fetch_one(&mut *conn)
            .await?;
    if slug != confirm.as_str() {
        let wrong = "`confirm` is not the address of this workspace";
        return Err(Refusal::new(ApiErrorCode::BadRequest, wrong).into());
    }
    let pages = decode(count_pages(conn, workspace).await?)?;
    sqlx::query("UPDATE workspaces SET deleted_at = now() WHERE id = $1")
        .bind(workspace.0)
        .execute(&mut *conn)
        .await?;
    // Nobody gets into a workspace without being a member, not even to look. With them go their tokens, and
    // what was given to them.
    sqlx::query("DELETE FROM invites WHERE workspace_id = $1")
        .bind(workspace.0)
        .execute(&mut *conn)
        .await?;
    sqlx::query("DELETE FROM public_links WHERE workspace_id = $1")
        .bind(workspace.0)
        .execute(&mut *conn)
        .await?;
    let members = sqlx::query("DELETE FROM memberships WHERE workspace_id = $1")
        .bind(workspace.0)
        .execute(&mut *conn)
        .await?;
    // In the server's log, because the workspace's own goes with it.
    let entry = InstanceAudit::WorkspaceDeleted {
        workspace,
        name: &decode(name)?,
        pages,
        members: members.rows_affected(),
    };
    entry.record(conn, Actor::Account(by)).await
}

impl Db {
    /// The workspace, with the caller's role in it.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_WORKSPACE`] if it was deleted just now. Otherwise fails if the query fails.
    pub async fn workspace(&self, scope: &Scope) -> Result<WorkspaceSummary, DbError> {
        let mut conn = self.pool.acquire().await?;
        summary(&mut conn, scope).await
    }

    /// Renames the workspace. Its address stays as it is, so links to it stay valid.
    ///
    /// # Errors
    ///
    /// `forbidden` below admin. Otherwise fails if a query fails.
    pub async fn rename_workspace(
        &self,
        scope: &Scope,
        name: &WorkspaceName,
    ) -> Result<WorkspaceSummary, DbError> {
        retry(|| self.rename_workspace_once(scope, name)).await
    }

    async fn rename_workspace_once(
        &self,
        scope: &Scope,
        name: &WorkspaceName,
    ) -> Result<WorkspaceSummary, DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.require(WorkspaceRole::Admin)?;
        if tx.needs_approval() {
            let name = "SELECT name FROM workspaces WHERE id = $1";
            let name = sqlx::query_scalar::<_, String>(name).bind(scope.workspace_id().0);
            let name = decode(name.fetch_one(tx.conn()).await?)?;
            tx.tell_name(Named::Workspace(name)).await?;
        }
        tx.tell_subject(scope.workspace_id().0);
        let slug: String =
            sqlx::query_scalar("UPDATE workspaces SET name = $2 WHERE id = $1 RETURNING slug")
                .bind(scope.workspace_id().0)
                .bind(name.as_str())
                .fetch_one(tx.conn())
                .await?;
        let renamed = WorkspaceSummary {
            id: scope.workspace_id(),
            name: name.clone(),
            slug: decode(slug)?,
            role: tx.scope().shown_role(),
        };
        tx.audit(&WorkspaceAudit::WorkspaceRenamed { to: name })
            .await?;
        tx.signal(WorkspaceSignal::WorkspaceChanged);
        tx.commit().await?;
        Ok(renamed)
    }

    /// Deletes the workspace and everything in it. `confirm` is its address, typed by the caller.
    ///
    /// From then on nobody finds it, and its address is free. Its rows go afterwards: see `removal.rs`.
    ///
    /// # Errors
    ///
    /// `forbidden` below owner, `bad_request` if `confirm` is not the address. Otherwise fails if a
    /// query fails.
    pub async fn delete_workspace(
        &self,
        scope: &Scope,
        confirm: &WorkspaceSlug,
    ) -> Result<(), DbError> {
        let deleted = retry(|| self.delete_workspace_once(scope, confirm)).await;
        // Also if nobody knows whether it was stored.
        self.dropped.notify_one();
        deleted
    }

    async fn delete_workspace_once(
        &self,
        scope: &Scope,
        confirm: &WorkspaceSlug,
    ) -> Result<(), DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.require(WorkspaceRole::Owner)?;
        end_workspace(tx.conn(), scope.workspace_id(), confirm, scope.user_id()).await?;
        tx.signal(WorkspaceSignal::WorkspaceDeleted);
        tx.commit().await
    }
}
