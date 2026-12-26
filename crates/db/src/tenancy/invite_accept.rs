//! Joining a workspace with an invite.

use sqlx::PgConnection;
use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    InstanceRole, InviteId, InvitePreview, InviteRole, InviteToken, InviteViewer, UserId,
    WorkspaceId, WorkspaceSummary,
};

use super::workspaces::summary;
use crate::codec::decode;
use crate::identity::insert_account;
use crate::identity::sessions::insert_session;
use crate::scope::hold_session;
use crate::write::{LockedTx, WorkspaceTx, retry};
use crate::{Db, DbError, NewAccount, NewSession, Refusal, SecretHash, SessionPrincipal};

/// Who accepts an invite.
#[derive(Debug, Clone, Copy)]
pub enum Invitee<'a> {
    /// Somebody who is signed in. An API token cannot accept for them.
    Current(&'a SessionPrincipal),
    /// Somebody new, who is signed in with `session` afterwards.
    New {
        account: NewAccount<'a>,
        session: NewSession<'a>,
    },
}

/// The invite whose link holds the secret with the hash `$1`, while it works: it is neither used nor
/// expired, and whoever made it could still make it now.
macro_rules! usable_invite {
    ($columns:literal, $joins:literal, $lock:literal) => {
        concat!(
            "SELECT ",
            $columns,
            " FROM invites i
                JOIN workspaces w ON w.id = i.workspace_id
                JOIN users c ON c.id = i.created_by AND c.disabled_at IS NULL
                JOIN memberships m ON m.workspace_id = i.workspace_id AND m.user_id = i.created_by
                 AND m.role IN ('owner', 'admin') ",
            $joins,
            " WHERE i.token_sha256 = $1 AND i.accepted_at IS NULL AND i.expires_at > now() ",
            $lock
        )
    };
}

/// Whether there is such an invite. Decides nothing, because nothing is locked.
const LOOK: &str = usable_invite!("i.workspace_id, i.id, i.role", "", "");

/// The invite, for use. The lock of the workspace is held, and the account of whoever made the invite is
/// locked here: it cannot be disabled before the transaction ends, however long that waits for something
/// else. Nothing else that this reads can change without the lock of the workspace, except that a
/// password reset of the maker deletes the invite.
///
/// This waits for such a reset, but may still find the invite: after the wait Postgres reads the locked
/// row again, and no other. [`OpenInvite::accept`] is what notices.
const CLAIM: &str = usable_invite!("i.workspace_id, i.id, i.role", "", "FOR SHARE OF c");

/// An invite that was found to work while the lock of its workspace was held. Whoever has it also has
/// that [`LockedTx`]. Only [`OpenInvite::accept`] makes sure that it is still there (see [`CLAIM`]), so
/// commit nothing that rests on it before that.
#[derive(Debug)]
pub(crate) struct OpenInvite {
    workspace: WorkspaceId,
    id: InviteId,
    role: InviteRole,
}

impl OpenInvite {
    /// Runs [`LOOK`] or [`CLAIM`].
    async fn find(
        conn: &mut PgConnection,
        statement: &'static str,
        token: &SecretHash<InviteToken>,
    ) -> Result<Self, DbError> {
        let row: Option<(Uuid, Uuid, String)> = sqlx::query_as(statement)
            .bind(token.as_bytes())
            .fetch_optional(conn)
            .await?;
        let (workspace, id, role) = row.ok_or(Refusal::LINK_INVALID)?;
        Ok(Self {
            workspace: WorkspaceId(workspace),
            id: InviteId(id),
            role: decode(role.as_str())?,
        })
    }

    /// Uses the invite up and makes `user` a member, in the transaction it was opened in.
    ///
    /// Refuses a member as [`Refusal::ALREADY_A_MEMBER`]. The transaction is gone then, so the invite
    /// stays open. Refuses as [`Refusal::LINK_INVALID`] an invite that is gone: a password reset of
    /// whoever made it deletes it without the lock of the workspace (see [`CLAIM`]).
    pub(crate) async fn accept(
        self,
        mut tx: LockedTx,
        user: UserId,
    ) -> Result<WorkspaceTx, DbError> {
        let used = sqlx::query(
            "UPDATE invites SET accepted_at = now(), accepted_by = $3
              WHERE workspace_id = $1 AND id = $2",
        )
        .bind(self.workspace.0)
        .bind(self.id.0)
        .bind(user.0)
        .execute(tx.conn())
        .await?;
        if used.rows_affected() == 0 {
            return Err(Refusal::LINK_INVALID.into());
        }
        tx.join(user, self.role.into()).await
    }
}

#[derive(sqlx::FromRow)]
struct PreviewRow {
    role: String,
    expires_at: OffsetDateTime,
    workspace_name: String,
    workspace_slug: String,
    invited_by: String,
    viewer_name: Option<String>,
    is_member: bool,
}

impl TryFrom<PreviewRow> for InvitePreview {
    type Error = DbError;

    fn try_from(row: PreviewRow) -> Result<Self, DbError> {
        let viewer = match row.viewer_name {
            None => InviteViewer::Anonymous,
            Some(_) if row.is_member => InviteViewer::Member {
                slug: decode(row.workspace_slug)?,
            },
            Some(name) => InviteViewer::SignedIn {
                display_name: decode(name)?,
            },
        };
        Ok(Self {
            workspace_name: decode(row.workspace_name)?,
            role: decode(row.role.as_str())?,
            invited_by: Some(decode(row.invited_by)?),
            expires_at: row.expires_at.into(),
            viewer,
        })
    }
}

impl Db {
    /// What an invite link leads to, for whoever looks at it.
    ///
    /// # Errors
    ///
    /// [`Refusal::LINK_INVALID`] for a link that does not work, whatever the reason. Otherwise fails
    /// if the query fails.
    pub async fn preview_invite(
        &self,
        token: &SecretHash<InviteToken>,
        viewer: Option<&SessionPrincipal>,
    ) -> Result<InvitePreview, DbError> {
        let row: Option<PreviewRow> = sqlx::query_as(usable_invite!(
            "i.role, i.expires_at, w.name AS workspace_name, w.slug AS workspace_slug,
             c.display_name AS invited_by, v.display_name AS viewer_name,
             vm.user_id IS NOT NULL AS is_member",
            "LEFT JOIN users v ON v.id = $2
             LEFT JOIN memberships vm ON vm.workspace_id = i.workspace_id AND vm.user_id = v.id",
            ""
        ))
        .bind(token.as_bytes())
        .bind(viewer.map(|viewer| viewer.user_id().0))
        .fetch_optional(&self.pool)
        .await?;
        row.ok_or(Refusal::LINK_INVALID)?.try_into()
    }

    /// Finds an invite by its link and takes the lock of its workspace, under which nobody else can
    /// use, renew or revoke it. Only a password reset of its maker can still end it. Call
    /// [`OpenInvite::accept`] with the transaction next.
    ///
    /// Refuses a link that does not work as [`Refusal::LINK_INVALID`], whatever the reason.
    pub(crate) async fn open_invite(
        &self,
        token: &SecretHash<InviteToken>,
    ) -> Result<(LockedTx, OpenInvite), DbError> {
        // Before the lock, so that a link that does not work holds nobody up. The connection goes
        // back at once: waiting for the lock must not take one.
        let seen = {
            let mut conn = self.pool.acquire().await?;
            OpenInvite::find(&mut conn, LOOK, token).await?
        };
        let mut tx = match self.write_as_invitee(seen.workspace).await {
            // Deleted just now, and its invites with it.
            Err(DbError::Refused(Refusal::NO_WORKSPACE)) => {
                return Err(Refusal::LINK_INVALID.into());
            }
            tx => tx?,
        };
        let invite = OpenInvite::find(tx.conn(), CLAIM, token).await?;
        Ok((tx, invite))
    }

    /// Joins the workspace of an invite, and signs a new account in.
    ///
    /// Hashing a password is slow, so call [`Db::preview_invite`] before that for a new account: a
    /// made-up link then costs nothing. Whether the invite works is checked again here.
    ///
    /// # Errors
    ///
    /// [`Refusal::LINK_INVALID`] for a link that does not work, [`Refusal::ALREADY_A_MEMBER`],
    /// [`Refusal::SIGN_IN_FIRST`] if the session has ended, and `email_taken`. The invite stays open
    /// then. Otherwise fails if a query fails.
    pub async fn accept_invite(
        &self,
        token: &SecretHash<InviteToken>,
        invitee: Invitee<'_>,
    ) -> Result<WorkspaceSummary, DbError> {
        retry(|| self.accept_invite_once(token, invitee)).await
    }

    async fn accept_invite_once(
        &self,
        token: &SecretHash<InviteToken>,
        invitee: Invitee<'_>,
    ) -> Result<WorkspaceSummary, DbError> {
        let (mut tx, invite) = self.open_invite(token).await?;
        let mut tx = match invitee {
            Invitee::Current(session) => {
                hold_session(tx.conn(), invite.workspace, session.session_id()).await?;
                invite.accept(tx, session.user_id()).await?
            }
            Invitee::New { account, session } => {
                let user = insert_account(tx.conn(), account, InstanceRole::User).await?;
                let mut tx = invite.accept(tx, user).await?;
                insert_session(tx.conn(), user, session).await?;
                tx
            }
        };
        let scope = tx.scope().clone();
        let joined = summary(tx.conn(), &scope).await?;
        tx.commit().await?;
        Ok(joined)
    }
}
