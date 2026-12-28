//! What admins of the server see of workspaces that they need not be in, and how they end one. Nothing of what is
//! inside: they see that it is there, whose it is and how much room it takes.

use time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{AdminWorkspace, WorkspaceId, WorkspaceSlug};

use super::members::person;
use super::workspaces::end_workspace;
use crate::codec::decode;
use crate::principal::still_admin;
use crate::write::retry;
use crate::{Db, DbError, InstanceAdmin, WorkspaceSignal};

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    name: String,
    slug: String,
    created_by: Option<Uuid>,
    creator_name: Option<String>,
    created_at: OffsetDateTime,
    members: i64,
    files_mib: i64,
}

impl TryFrom<Row> for AdminWorkspace {
    type Error = DbError;

    fn try_from(row: Row) -> Result<Self, DbError> {
        Ok(Self {
            id: WorkspaceId(row.id),
            name: decode(row.name)?,
            slug: decode(row.slug)?,
            made_by: person(row.created_by, row.creator_name)?,
            created_at: row.created_at.into(),
            members: decode(row.members)?,
            files_mib: decode(row.files_mib)?,
        })
    }
}

impl Db {
    /// Every workspace on this server, by name.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn workspaces_for_admins(
        &self,
        _: &InstanceAdmin,
    ) -> Result<Vec<AdminWorkspace>, DbError> {
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT w.id, w.name, w.slug, w.created_by, u.display_name AS creator_name, w.created_at,
                    (SELECT count(*) FROM memberships m WHERE m.workspace_id = w.id) AS members,
                    coalesce(ceil(s.charged_bytes / 1048576.0), 0)::bigint AS files_mib
               FROM workspaces w LEFT JOIN users u ON u.id = w.created_by
               LEFT JOIN workspace_storage s ON s.workspace_id = w.id
              WHERE w.deleted_at IS NULL ORDER BY lower(w.name), w.id",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(AdminWorkspace::try_from).collect()
    }

    /// Deletes a workspace as [`Db::delete_workspace`] does, for an admin of the server, who need not be in it.
    ///
    /// # Errors
    ///
    /// `forbidden` if `admin` is none any more, `not_found` if there is no such workspace, `bad_request` if
    /// `confirm` is not its address. Otherwise fails if a query fails.
    pub async fn delete_any_workspace(
        &self,
        admin: &InstanceAdmin,
        workspace: WorkspaceId,
        confirm: &WorkspaceSlug,
    ) -> Result<(), DbError> {
        let deleted = retry(|| self.delete_any_workspace_once(admin, workspace, confirm)).await;
        // Also if nobody knows whether it was stored.
        self.dropped.notify_one();
        deleted
    }

    async fn delete_any_workspace_once(
        &self,
        admin: &InstanceAdmin,
        workspace: WorkspaceId,
        confirm: &WorkspaceSlug,
    ) -> Result<(), DbError> {
        let mut tx = self.write_as_invitee(workspace, admin).await?;
        // After the lock of the workspace, which may have taken a while.
        still_admin(tx.conn(), admin).await?;
        end_workspace(tx.conn(), workspace, confirm, admin.user_id()).await?;
        tx.signal(WorkspaceSignal::WorkspaceDeleted);
        tx.commit().await
    }
}
