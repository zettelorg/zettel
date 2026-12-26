//! One's own account.

use uuid::Uuid;
use zettel_api::{
    ApiErrorCode, DisplayName, EmailAddress, Me, UserId, WorkspaceId, WorkspaceSummary,
};

use crate::codec::decode;
use crate::{Db, DbError, Refusal, SessionPrincipal};

/// An account about to be made.
#[derive(Debug, Clone, Copy)]
pub struct NewAccount<'a> {
    pub email: &'a EmailAddress,
    pub display_name: &'a DisplayName,
    pub password_hash: &'a str,
}

impl Db {
    /// The signed-in account and its workspaces.
    ///
    /// # Errors
    ///
    /// Fails if a query fails, or as `unauthenticated` if the account is gone.
    pub async fn me(&self, principal: &SessionPrincipal) -> Result<Me, DbError> {
        self.account(principal.user_id()).await
    }

    pub(super) async fn account(&self, user_id: UserId) -> Result<Me, DbError> {
        let row: Option<(String, String, String)> =
            sqlx::query_as("SELECT email, display_name, instance_role FROM users WHERE id = $1")
                .bind(user_id.0)
                .fetch_optional(&self.pool)
                .await?;
        let (email, display_name, instance_role) =
            row.ok_or(Refusal::new(ApiErrorCode::Unauthenticated, "sign in first"))?;
        Ok(Me {
            user_id,
            email: decode(email)?,
            display_name: decode(display_name)?,
            instance_role: decode(instance_role.as_str())?,
            workspaces: self.workspaces_of(user_id).await?,
        })
    }

    async fn workspaces_of(&self, user_id: UserId) -> Result<Vec<WorkspaceSummary>, DbError> {
        let rows: Vec<(Uuid, String, String, String)> = sqlx::query_as(
            "SELECT w.id, w.name, w.slug, m.role
               FROM memberships m JOIN workspaces w ON w.id = m.workspace_id
              WHERE m.user_id = $1 ORDER BY lower(w.name), w.id",
        )
        .bind(user_id.0)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|(id, name, slug, role)| {
                Ok(WorkspaceSummary {
                    id: WorkspaceId(id),
                    name: decode(name)?,
                    slug: decode(slug)?,
                    role: decode(role.as_str())?,
                })
            })
            .collect()
    }
}
