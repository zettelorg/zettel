//! One's own account.

use uuid::Uuid;
use zettel_api::{DisplayName, EmailAddress, Me, UserId, WorkspaceId, WorkspaceSummary};

use crate::codec::decode;
use crate::{Db, DbError, PasswordHash, Refusal, SessionPrincipal};

/// An account about to be made.
#[derive(Debug, Clone, Copy)]
pub struct NewAccount<'a> {
    pub email: &'a EmailAddress,
    pub display_name: &'a DisplayName,
    pub password_hash: &'a PasswordHash,
}

#[derive(sqlx::FromRow)]
struct AccountRow {
    email: String,
    display_name: String,
    instance_role: String,
}

/// A workspace somebody is in, and their role there.
#[derive(sqlx::FromRow)]
struct MembershipRow {
    id: Uuid,
    name: String,
    slug: String,
    role: String,
}

impl Db {
    /// The signed-in account and its workspaces. Whether it is an admin depends on the session too:
    /// see [`SessionPrincipal::instance_role`].
    ///
    /// # Errors
    ///
    /// Fails if a query fails, or as `unauthenticated` if the account is gone.
    pub async fn me(&self, principal: &SessionPrincipal) -> Result<Me, DbError> {
        Ok(Me {
            instance_role: principal.instance_role(),
            ..self.account(principal.user_id()).await?
        })
    }

    /// The account with the role that another admin gave it, which is the one it has after signing
    /// in with a password.
    pub(super) async fn account(&self, user_id: UserId) -> Result<Me, DbError> {
        let row: Option<AccountRow> =
            sqlx::query_as("SELECT email, display_name, instance_role FROM users WHERE id = $1")
                .bind(user_id.0)
                .fetch_optional(&self.pool)
                .await?;
        let row = row.ok_or(Refusal::SIGN_IN_FIRST)?;
        Ok(Me {
            user_id,
            email: decode(row.email)?,
            display_name: decode(row.display_name)?,
            instance_role: decode(row.instance_role.as_str())?,
            workspaces: self.workspaces_of(user_id).await?,
        })
    }

    async fn workspaces_of(&self, user_id: UserId) -> Result<Vec<WorkspaceSummary>, DbError> {
        let rows: Vec<MembershipRow> = sqlx::query_as(
            "SELECT w.id, w.name, w.slug, m.role
               FROM memberships m JOIN workspaces w ON w.id = m.workspace_id
              WHERE m.user_id = $1 ORDER BY lower(w.name), w.id",
        )
        .bind(user_id.0)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|row| {
                Ok(WorkspaceSummary {
                    id: WorkspaceId(row.id),
                    name: decode(row.name)?,
                    slug: decode(row.slug)?,
                    role: decode(row.role.as_str())?,
                })
            })
            .collect()
    }
}
