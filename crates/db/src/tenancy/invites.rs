//! A workspace's invites, for its admins. Using one is in `invite_accept.rs`.
//!
//! An invite to a single page is not theirs to see: they may have no access to it. So every statement
//! here asks for `page_id IS NULL`.

use sqlx::PgConnection;
use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    ApiErrorCode, Invite, InviteGrant, InviteId, InviteStatus, InviteToken, NewInvite, Timestamp,
    UserId, WorkspaceId, WorkspaceRole,
};

use super::{person, read_all};
use crate::codec::decode;
use crate::write::retry;
use crate::{Db, DbError, Refusal, Scope, SecretHash, WorkspaceAudit};

const NO_INVITE: Refusal = Refusal::new(ApiErrorCode::NotFound, "no such invite");

const OVER: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "this invite has been accepted or has expired",
);

const ACCEPTED: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "this invite has been accepted, so there is nothing to withdraw",
);

#[derive(sqlx::FromRow)]
struct InviteRow {
    id: Uuid,
    role: String,
    label: String,
    created_at: OffsetDateTime,
    expires_at: OffsetDateTime,
    has_expired: bool,
    accepted_at: Option<OffsetDateTime>,
    accepted_by: Option<Uuid>,
    accepted_by_name: Option<String>,
}

impl TryFrom<InviteRow> for Invite {
    type Error = DbError;

    fn try_from(row: InviteRow) -> Result<Self, DbError> {
        let status = match row.accepted_at {
            Some(at) => InviteStatus::Accepted {
                at: at.into(),
                by: person(row.accepted_by, row.accepted_by_name)?,
            },
            None if row.has_expired => InviteStatus::Expired,
            None => InviteStatus::Pending,
        };
        Ok(Self {
            id: InviteId(row.id),
            grant: InviteGrant::Workspace {
                role: decode(row.role.as_str())?,
            },
            label: decode(row.label)?,
            created_at: row.created_at.into(),
            expires_at: row.expires_at.into(),
            status,
        })
    }
}

/// Deletes the open invites to the workspace that `user` made, because they may not make any now. Those
/// that were accepted stay in the list. Those to a page end with another right, and are looked at by
/// `prune_page_invites`.
pub(super) async fn end_invites_of(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
    user: UserId,
) -> Result<(), DbError> {
    sqlx::query(
        "DELETE FROM invites
          WHERE workspace_id = $1 AND created_by = $2 AND accepted_at IS NULL AND page_id IS NULL",
    )
    .bind(workspace.0)
    .bind(user.0)
    .execute(conn)
    .await?;
    Ok(())
}

/// Deletes the open invites that `user` made in any workspace, and returns them. For a password reset:
/// whoever held the account may have made one, to come back in with.
///
/// This is the one change of invites without the lock of their workspace. A reset must not fail because
/// some workspace is busy, and an intruder could keep one busy. So whoever changes an invite under that
/// lock has to look at how many rows changed. Call it when the account is locked and its sessions and
/// API tokens are gone: nobody can make another invite in its name then.
pub(crate) async fn end_all_invites_of(
    conn: &mut PgConnection,
    user: UserId,
) -> Result<Vec<(WorkspaceId, InviteId)>, DbError> {
    let ended: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "DELETE FROM invites WHERE created_by = $1 AND accepted_at IS NULL
         RETURNING workspace_id, id",
    )
    .bind(user.0)
    .fetch_all(conn)
    .await?;
    Ok(ended
        .into_iter()
        .map(|(workspace, invite)| (WorkspaceId(workspace), InviteId(invite)))
        .collect())
}

impl Db {
    /// The invites to the workspace, newest first. Those that were accepted or expired over 30 days
    /// ago are left out.
    ///
    /// # Errors
    ///
    /// `forbidden` below admin. Otherwise fails if the query fails.
    pub async fn invites(&self, scope: &Scope) -> Result<Vec<Invite>, DbError> {
        scope.require(WorkspaceRole::Admin)?;
        let rows: Vec<InviteRow> = sqlx::query_as(
            "SELECT i.id, i.role, i.label, i.created_at, i.expires_at,
                    i.expires_at <= now() AS has_expired, i.accepted_at, i.accepted_by,
                    u.display_name AS accepted_by_name
               FROM invites i LEFT JOIN users u ON u.id = i.accepted_by
              WHERE i.workspace_id = $1 AND i.page_id IS NULL
                AND coalesce(i.accepted_at, i.expires_at) > now() - interval '30 days'
              ORDER BY i.created_at DESC, i.id DESC",
        )
        .bind(scope.workspace_id().0)
        .fetch_all(&self.pool)
        .await?;
        read_all(rows)
    }

    /// Makes an invite whose link holds the secret behind `token`.
    ///
    /// # Errors
    ///
    /// `forbidden` below admin. Otherwise fails if a query fails.
    pub async fn create_invite(
        &self,
        scope: &Scope,
        new: &NewInvite,
        token: &SecretHash<InviteToken>,
    ) -> Result<Invite, DbError> {
        retry(|| self.create_invite_once(scope, new, token)).await
    }

    async fn create_invite_once(
        &self,
        scope: &Scope,
        new: &NewInvite,
        token: &SecretHash<InviteToken>,
    ) -> Result<Invite, DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.require(WorkspaceRole::Admin)?;
        let id = InviteId::generate();
        let (created_at, expires_at): (OffsetDateTime, OffsetDateTime) = sqlx::query_as(
            "INSERT INTO invites (workspace_id, id, token_sha256, role, label, created_by, expires_at)
             VALUES ($1, $2, $3, $4, $5, $6, now() + make_interval(days => $7))
             RETURNING created_at, expires_at",
        )
        .bind(scope.workspace_id().0)
        .bind(id.0)
        .bind(token.as_bytes())
        .bind(new.role.as_str())
        .bind(new.label.as_str())
        .bind(scope.user_id().0)
        .bind(i32::from(new.lifetime.days()))
        .fetch_one(tx.conn())
        .await?;
        let entry = WorkspaceAudit::InviteCreated {
            invite: id,
            role: new.role,
        };
        tx.audit(&entry).await?;
        tx.commit().await?;
        Ok(Invite {
            id,
            grant: InviteGrant::Workspace { role: new.role },
            label: new.label.clone(),
            created_at: created_at.into(),
            expires_at: expires_at.into(),
            status: InviteStatus::Pending,
        })
    }

    /// Replaces the link of an open invite, and returns when it expires, which stays the same. The
    /// invite is the caller's from now on, and ends when they may not invite any more.
    ///
    /// # Errors
    ///
    /// `forbidden` below admin, `not_found` for an unknown invite, `conflict` for one that was
    /// accepted or has expired. Otherwise fails if a query fails.
    pub async fn renew_invite_link(
        &self,
        scope: &Scope,
        id: InviteId,
        token: &SecretHash<InviteToken>,
    ) -> Result<Timestamp, DbError> {
        retry(|| self.renew_invite_link_once(scope, id, token)).await
    }

    async fn renew_invite_link_once(
        &self,
        scope: &Scope,
        id: InviteId,
        token: &SecretHash<InviteToken>,
    ) -> Result<Timestamp, DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.require(WorkspaceRole::Admin)?;
        let is_open: Option<bool> = sqlx::query_scalar(
            "SELECT accepted_at IS NULL AND expires_at > now() FROM invites
              WHERE workspace_id = $1 AND id = $2 AND page_id IS NULL",
        )
        .bind(scope.workspace_id().0)
        .bind(id.0)
        .fetch_optional(tx.conn())
        .await?;
        if !is_open.ok_or(NO_INVITE)? {
            return Err(OVER.into());
        }
        // Gone by now if whoever made it has reset their password: see `end_all_invites_of`.
        let expires_at: Option<OffsetDateTime> = sqlx::query_scalar(
            "UPDATE invites SET token_sha256 = $3, created_by = $4
              WHERE workspace_id = $1 AND id = $2 RETURNING expires_at",
        )
        .bind(scope.workspace_id().0)
        .bind(id.0)
        .bind(token.as_bytes())
        .bind(scope.user_id().0)
        .fetch_optional(tx.conn())
        .await?;
        let expires_at = expires_at.ok_or(NO_INVITE)?;
        tx.audit(&WorkspaceAudit::InviteLinkRenewed { invite: id })
            .await?;
        tx.commit().await?;
        Ok(expires_at.into())
    }

    /// Deletes an invite, so that its link stops working.
    ///
    /// # Errors
    ///
    /// `forbidden` below admin, `not_found` for an unknown invite, `conflict` for one that was
    /// accepted: whoever used it is a member now. Otherwise fails if a query fails.
    pub async fn revoke_invite(&self, scope: &Scope, id: InviteId) -> Result<(), DbError> {
        retry(|| self.revoke_invite_once(scope, id)).await
    }

    async fn revoke_invite_once(&self, scope: &Scope, id: InviteId) -> Result<(), DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.require(WorkspaceRole::Admin)?;
        let was_accepted: Option<bool> = sqlx::query_scalar(
            "SELECT accepted_at IS NOT NULL FROM invites
              WHERE workspace_id = $1 AND id = $2 AND page_id IS NULL",
        )
        .bind(scope.workspace_id().0)
        .bind(id.0)
        .fetch_optional(tx.conn())
        .await?;
        if was_accepted.ok_or(NO_INVITE)? {
            return Err(ACCEPTED.into());
        }
        let deleted = sqlx::query("DELETE FROM invites WHERE workspace_id = $1 AND id = $2")
            .bind(scope.workspace_id().0)
            .bind(id.0)
            .execute(tx.conn())
            .await?;
        // Gone by now if whoever made it has reset their password: see `end_all_invites_of`.
        if deleted.rows_affected() == 0 {
            return Err(NO_INVITE.into());
        }
        tx.audit(&WorkspaceAudit::InviteRevoked { invite: id })
            .await?;
        tx.commit().await
    }
}
