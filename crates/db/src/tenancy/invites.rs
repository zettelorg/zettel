//! Invites: what is the same for every kind, and those to the workspace, for its admins. Those to a single
//! page are in `page_invites.rs`, and using one is in `invite_accept.rs`.
//!
//! An invite to a page is not for the admins to see, who may have no access to it, and one to the
//! workspace is not for whoever has full access to a page. So every statement here takes an
//! [`InvitedTo`], and finds nothing else.

use anyhow::anyhow;
use sqlx::PgConnection;
use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    AccessLevel, ApiErrorCode, GuestLevel, Invite, InviteGrant, InviteId, InviteLabel,
    InviteLifetime, InviteRole, InviteStatus, InviteToken, Made, NewInvite, PageId, Timestamp,
    UserId, WorkspaceId, WorkspaceRole,
};

use super::{person, read_all};
use crate::codec::decode;
use crate::write::{WorkspaceTx, retry};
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

/// Which invites somebody is allowed to work with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum InvitedTo {
    Workspace,
    Page(PageId),
}

impl InvitedTo {
    /// For `page_id IS NOT DISTINCT FROM`.
    fn page_id(self) -> Option<Uuid> {
        match self {
            Self::Workspace => None,
            Self::Page(page) => Some(page.0),
        }
    }

    /// The line for the log about an invite that was withdrawn.
    fn revoked(self, invite: InviteId) -> WorkspaceAudit<'static> {
        match self {
            Self::Workspace => WorkspaceAudit::InviteRevoked { invite },
            Self::Page(_) => WorkspaceAudit::PageInviteRevoked { invite },
        }
    }

    /// The same for one that got a new link.
    fn renewed(self, invite: InviteId) -> WorkspaceAudit<'static> {
        match self {
            Self::Workspace => WorkspaceAudit::InviteLinkRenewed { invite },
            Self::Page(_) => WorkspaceAudit::PageInviteLinkRenewed { invite },
        }
    }
}

/// Reads what an invite gives from its columns.
pub(super) fn invite_grant(
    role: &str,
    page: Option<Uuid>,
    level: Option<i16>,
) -> Result<InviteGrant, DbError> {
    match (page, level) {
        (None, None) => Ok(InviteGrant::Workspace {
            role: decode(role)?,
        }),
        (Some(page), Some(level)) => Ok(InviteGrant::Page {
            page_id: PageId(page),
            level: guest_level(level)?,
        }),
        (Some(_), None) | (None, Some(_)) => Err(DbError::Internal(anyhow!(
            "an invite has half of what one to a page has"
        ))),
    }
}

fn guest_level(stored: i16) -> Result<GuestLevel, DbError> {
    match decode(stored)? {
        AccessLevel::View => Ok(GuestLevel::View),
        AccessLevel::Comment => Ok(GuestLevel::Comment),
        AccessLevel::Edit => Ok(GuestLevel::Edit),
        AccessLevel::Full => Err(DbError::Internal(anyhow!(
            "an invite would give a guest full access"
        ))),
    }
}

/// The three columns of a new invite that [`invite_grant`] reads.
fn grant_columns(grant: InviteGrant) -> (InviteRole, Option<Uuid>, Option<i16>) {
    match grant {
        InviteGrant::Workspace { role } => (role, None, None),
        InviteGrant::Page { page_id, level } => (
            InviteRole::Guest,
            Some(page_id.0),
            Some(AccessLevel::from(level).as_i16()),
        ),
    }
}

#[derive(sqlx::FromRow)]
struct InviteRow {
    id: Uuid,
    role: String,
    page_id: Option<Uuid>,
    level: Option<i16>,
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
            grant: invite_grant(&row.role, row.page_id, row.level)?,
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

/// Deletes the open invites that `user` made in any workspace, and returns the line for the log of each. For a password reset:
/// whoever held the account may have made one, to come back in with.
///
/// This is the one change of invites without the lock of their workspace. A reset must not fail because
/// some workspace is busy, and an intruder could keep one busy. So whoever changes an invite under that
/// lock has to look at how many rows changed. Call it when the account is locked and its sessions and
/// API tokens are gone: nobody can make another invite in its name then.
pub(crate) async fn end_all_invites_of(
    conn: &mut PgConnection,
    user: UserId,
) -> Result<Vec<(WorkspaceId, WorkspaceAudit<'static>)>, DbError> {
    let ended: Vec<(Uuid, Uuid, Option<Uuid>)> = sqlx::query_as(
        "DELETE FROM invites WHERE created_by = $1 AND accepted_at IS NULL
         RETURNING workspace_id, id, page_id",
    )
    .bind(user.0)
    .fetch_all(conn)
    .await?;
    Ok(ended
        .into_iter()
        .map(|(workspace, invite, page)| {
            let to = page.map_or(InvitedTo::Workspace, |page| InvitedTo::Page(PageId(page)));
            (WorkspaceId(workspace), to.revoked(InviteId(invite)))
        })
        .collect())
}

/// The invites to `to`, newest first. Those that were accepted or expired over 30 days ago are left out.
pub(super) async fn list(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
    to: InvitedTo,
) -> Result<Vec<Invite>, DbError> {
    let rows: Vec<InviteRow> = sqlx::query_as(
        "SELECT i.id, i.role, i.page_id, i.level, i.label, i.created_at, i.expires_at,
                i.expires_at <= now() AS has_expired, i.accepted_at, i.accepted_by,
                u.display_name AS accepted_by_name
           FROM invites i LEFT JOIN users u ON u.id = i.accepted_by
          WHERE i.workspace_id = $1 AND i.page_id IS NOT DISTINCT FROM $2
            AND coalesce(i.accepted_at, i.expires_at) > now() - interval '30 days'
          ORDER BY i.created_at DESC, i.id DESC",
    )
    .bind(workspace.0)
    .bind(to.page_id())
    .fetch_all(conn)
    .await?;
    read_all(rows)
}

/// Stores and logs an invite whose link holds the secret behind `token`. The log says nothing about a
/// page, because admins read it.
pub(super) async fn store(
    tx: &mut WorkspaceTx,
    grant: InviteGrant,
    (label, lifetime): (&InviteLabel, InviteLifetime),
    token: &SecretHash<InviteToken>,
) -> Result<Invite, DbError> {
    let id = InviteId::generate();
    let (role, page_id, level) = grant_columns(grant);
    let (workspace, creator) = (tx.scope().workspace_id(), tx.scope().user_id());
    let (created_at, expires_at): (OffsetDateTime, OffsetDateTime) = sqlx::query_as(
        "INSERT INTO invites (workspace_id, id, token_sha256, role, label, created_by, page_id, level,
                              expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, now() + make_interval(days => $9))
         RETURNING created_at, expires_at",
    )
    .bind(workspace.0)
    .bind(id.0)
    .bind(token.as_bytes())
    .bind(role.as_str())
    .bind(label.as_str())
    .bind(creator.0)
    .bind(page_id)
    .bind(level)
    .bind(i32::from(lifetime.days()))
    .fetch_one(tx.conn())
    .await?;
    let entry = match grant {
        InviteGrant::Workspace { role } => WorkspaceAudit::InviteCreated { invite: id, role },
        InviteGrant::Page { .. } => WorkspaceAudit::PageInviteCreated { invite: id },
    };
    tx.audit(&entry).await?;
    tx.tell_made(Made::Invite { invite_id: id });
    Ok(Invite {
        id,
        grant,
        label: label.clone(),
        created_at: created_at.into(),
        expires_at: expires_at.into(),
        status: InviteStatus::Pending,
    })
}

/// Replaces the link of an open invite to `to`, makes it the caller's, and returns when it expires.
pub(super) async fn renew(
    tx: &mut WorkspaceTx,
    to: InvitedTo,
    id: InviteId,
    token: &SecretHash<InviteToken>,
) -> Result<Timestamp, DbError> {
    let (workspace, caller) = (tx.scope().workspace_id(), tx.scope().user_id());
    let is_open: Option<bool> = sqlx::query_scalar(
        "SELECT accepted_at IS NULL AND expires_at > now() FROM invites
          WHERE workspace_id = $1 AND id = $2 AND page_id IS NOT DISTINCT FROM $3",
    )
    .bind(workspace.0)
    .bind(id.0)
    .bind(to.page_id())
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
    .bind(workspace.0)
    .bind(id.0)
    .bind(token.as_bytes())
    .bind(caller.0)
    .fetch_optional(tx.conn())
    .await?;
    let expires_at = expires_at.ok_or(NO_INVITE)?;
    tx.audit(&to.renewed(id)).await?;
    Ok(expires_at.into())
}

/// Deletes an invite to `to` that nobody has used.
pub(super) async fn revoke(
    tx: &mut WorkspaceTx,
    to: InvitedTo,
    id: InviteId,
) -> Result<(), DbError> {
    let workspace = tx.scope().workspace_id();
    let was_accepted: Option<bool> = sqlx::query_scalar(
        "SELECT accepted_at IS NOT NULL FROM invites
          WHERE workspace_id = $1 AND id = $2 AND page_id IS NOT DISTINCT FROM $3",
    )
    .bind(workspace.0)
    .bind(id.0)
    .bind(to.page_id())
    .fetch_optional(tx.conn())
    .await?;
    if was_accepted.ok_or(NO_INVITE)? {
        return Err(ACCEPTED.into());
    }
    let deleted = sqlx::query("DELETE FROM invites WHERE workspace_id = $1 AND id = $2")
        .bind(workspace.0)
        .bind(id.0)
        .execute(tx.conn())
        .await?;
    // Gone by now if whoever made it has reset their password: see `end_all_invites_of`.
    if deleted.rows_affected() == 0 {
        return Err(NO_INVITE.into());
    }
    tx.audit(&to.revoked(id)).await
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
        let mut conn = self.pool.acquire().await?;
        list(&mut conn, scope.workspace_id(), InvitedTo::Workspace).await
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
        let grant = InviteGrant::Workspace { role: new.role };
        let invite = store(&mut tx, grant, (&new.label, new.lifetime), token).await?;
        tx.commit().await?;
        Ok(invite)
    }

    /// Replaces the link of an open invite, and returns when it expires, which stays the same. The
    /// invite is the caller's from now on, and ends when they may not invite any more.
    ///
    /// # Errors
    ///
    /// `forbidden` below admin, `not_found` for an unknown invite and for one to a page, `conflict` for
    /// one that was accepted or has expired. Otherwise fails if a query fails.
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
        let expires_at = renew(&mut tx, InvitedTo::Workspace, id, token).await?;
        tx.commit().await?;
        Ok(expires_at)
    }

    /// Deletes an invite, so that its link stops working.
    ///
    /// # Errors
    ///
    /// `forbidden` below admin, `not_found` for an unknown invite and for one to a page, `conflict` for
    /// one that was accepted: whoever used it is a member now. Otherwise fails if a query fails.
    pub async fn revoke_invite(&self, scope: &Scope, id: InviteId) -> Result<(), DbError> {
        retry(|| self.revoke_invite_once(scope, id)).await
    }

    async fn revoke_invite_once(&self, scope: &Scope, id: InviteId) -> Result<(), DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.require(WorkspaceRole::Admin)?;
        revoke(&mut tx, InvitedTo::Workspace, id).await?;
        tx.commit().await
    }
}
