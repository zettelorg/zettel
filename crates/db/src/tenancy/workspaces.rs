//! Workspaces.

use zettel_api::{NewWorkspace, WorkspaceName, WorkspaceRole, WorkspaceSummary};

use crate::codec::decode;
use crate::write::retry;
use crate::{Db, DbError, InstanceAdmin, Scope, WorkspaceAudit, WorkspaceSignal};

impl Db {
    /// Makes a workspace, whose first owner is `admin`.
    ///
    /// # Errors
    ///
    /// `slug_taken` if another workspace has the address. Otherwise fails if a query fails.
    pub async fn create_workspace(
        &self,
        admin: &InstanceAdmin,
        new: &NewWorkspace,
    ) -> Result<WorkspaceSummary, DbError> {
        let owner = admin.user_id();
        let tx = self.write().await?;
        let tx = tx.new_workspace(&new.name, &new.slug, owner).await?;
        let tx = tx.join(owner, WorkspaceRole::Owner).await?;
        let created = WorkspaceSummary {
            id: tx.scope().workspace_id(),
            name: new.name.clone(),
            slug: new.slug.clone(),
            role: tx.scope().shown_role(),
        };
        tx.commit().await?;
        Ok(created)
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
}
