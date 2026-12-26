//! Joining workspaces because of a group at the provider.

use std::collections::HashMap;

use uuid::Uuid;
use zettel_api::{InviteRole, UserId, WorkspaceId, WorkspaceSlug};

use crate::identity::locks::lock_enabled;
use crate::once::Unnamed;
use crate::write::retry;
use crate::{Db, DbError, Refusal};

impl Db {
    /// Makes `user` a member of every one of these workspaces that they are not in yet. Returns the
    /// addresses that no workspace has.
    ///
    /// Nothing is taken away and no role is changed, so leaving a group at the provider does nothing
    /// here. For somebody who is in all of them, which is the usual case, this is one query without a
    /// lock.
    ///
    /// # Errors
    ///
    /// Fails if a query fails. The workspaces that came before are joined then.
    pub async fn join_by_group(
        &self,
        user: UserId,
        workspaces: &[(WorkspaceSlug, InviteRole)],
    ) -> Result<Vec<WorkspaceSlug>, DbError> {
        let slugs: Vec<&str> = workspaces.iter().map(|(slug, _)| slug.as_str()).collect();
        let rows: Vec<(String, Uuid, bool)> = sqlx::query_as(
            "SELECT w.slug, w.id, m.user_id IS NOT NULL
               FROM workspaces w LEFT JOIN memberships m
                 ON m.workspace_id = w.id AND m.user_id = $1
              WHERE w.slug = ANY($2) AND w.deleted_at IS NULL",
        )
        .bind(user.0)
        .bind(slugs)
        .fetch_all(&self.pool)
        .await?;
        let found: HashMap<_, _> = rows
            .into_iter()
            .map(|(slug, id, is_member)| (slug, (WorkspaceId(id), is_member)))
            .collect();
        let mut unknown = Vec::new();
        for (slug, role) in workspaces {
            match found.get(slug.as_str()) {
                None => unknown.push(slug.clone()),
                Some((_, true)) => {}
                Some((id, false)) => retry(|| self.join_one(user, *id, *role)).await?,
            }
        }
        Ok(unknown)
    }

    /// Two sign-ins at once may both get here. The second one finds a member, or a workspace that was
    /// deleted meanwhile, and both are fine.
    async fn join_one(
        &self,
        user: UserId,
        workspace: WorkspaceId,
        role: InviteRole,
    ) -> Result<(), DbError> {
        let mut tx = match self.write_as_invitee(workspace, Unnamed::SigningIn).await {
            Err(DbError::Refused(Refusal::NO_WORKSPACE)) => return Ok(()),
            tx => tx?,
        };
        if !lock_enabled(tx.conn(), user).await? {
            return Ok(());
        }
        match tx.join_by_group(user, role.into()).await {
            Err(DbError::Refused(Refusal::ALREADY_A_MEMBER)) => Ok(()),
            tx => tx?.commit().await,
        }
    }
}
