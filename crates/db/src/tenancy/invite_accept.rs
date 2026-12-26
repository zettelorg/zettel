//! Joining a workspace with an invite.

use sqlx::PgConnection;
use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    ApiErrorCode, InviteId, InvitePreview, InviteRole, InviteToken, InviteViewer, UserId,
    WorkspaceId, WorkspaceSummary,
};

use super::workspaces::summary;
use crate::codec::decode;
use crate::identity::sessions::insert_session;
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

impl Refusal {
    /// For a setup, invite or reset link that cannot be used. One answer for all of them, so that it
    /// does not tell whether there ever was such a link.
    pub const LINK_INVALID: Self =
        Self::new(ApiErrorCode::LinkInvalid, "this link is not valid any more");
}

/// The invite whose link holds the secret with the hash `$1`, while it works: it is neither used nor
/// expired, and whoever made it could still make it now.
macro_rules! usable_invite {
    ($columns:literal, $joins:literal) => {
        concat!(
            "SELECT ",
            $columns,
            " FROM invites i
                JOIN workspaces w ON w.id = i.workspace_id
                JOIN users c ON c.id = i.created_by AND c.disabled_at IS NULL
                JOIN memberships m ON m.workspace_id = i.workspace_id AND m.user_id = i.created_by
                 AND m.role IN ('owner', 'admin') ",
            $joins,
            " WHERE i.token_sha256 = $1 AND i.accepted_at IS NULL AND i.expires_at > now()"
        )
    };
}

/// An invite that was found to work while the lock of its workspace was held. Whoever has it also has
/// that [`LockedTx`], and it is good for as long as that is open.
#[derive(Debug)]
pub(crate) struct OpenInvite {
    workspace: WorkspaceId,
    id: InviteId,
    role: InviteRole,
}

impl OpenInvite {
    /// Finds the invite as it is now.
    async fn find(
        conn: &mut PgConnection,
        token: &SecretHash<InviteToken>,
    ) -> Result<Self, DbError> {
        let row: Option<(Uuid, Uuid, String)> =
            sqlx::query_as(usable_invite!("i.workspace_id, i.id, i.role", ""))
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
    /// stays open.
    pub(crate) async fn accept(
        self,
        mut tx: LockedTx,
        user: UserId,
    ) -> Result<WorkspaceTx, DbError> {
        sqlx::query(
            "UPDATE invites SET accepted_at = now(), accepted_by = $3
              WHERE workspace_id = $1 AND id = $2",
        )
        .bind(self.workspace.0)
        .bind(self.id.0)
        .bind(user.0)
        .execute(tx.conn())
        .await?;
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

/// Makes an account that has no rights on the server.
async fn insert_account(
    conn: &mut PgConnection,
    account: NewAccount<'_>,
) -> Result<UserId, DbError> {
    let id = UserId::generate();
    sqlx::query(
        "INSERT INTO users (id, email, display_name, password_hash) VALUES ($1, $2, $3, $4)",
    )
    .bind(id.0)
    .bind(account.email.as_str())
    .bind(account.display_name.as_str())
    .bind(account.password_hash.as_str())
    .execute(conn)
    .await?;
    Ok(id)
}

/// The account behind `session`, unless it was signed out or disabled while the request waited.
async fn still_signed_in(
    conn: &mut PgConnection,
    session: &SessionPrincipal,
) -> Result<UserId, DbError> {
    let user: Option<Uuid> = sqlx::query_scalar(
        "SELECT u.id FROM sessions s JOIN users u ON u.id = s.user_id
          WHERE s.id = $1 AND u.disabled_at IS NULL",
    )
    .bind(session.session_id().0)
    .fetch_optional(conn)
    .await?;
    Ok(UserId(user.ok_or(Refusal::SIGN_IN_FIRST)?))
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
             LEFT JOIN memberships vm ON vm.workspace_id = i.workspace_id AND vm.user_id = v.id"
        ))
        .bind(token.as_bytes())
        .bind(viewer.map(|viewer| viewer.user_id().0))
        .fetch_optional(&self.pool)
        .await?;
        row.ok_or(Refusal::LINK_INVALID)?.try_into()
    }

    /// Finds an invite by its link and takes the lock of its workspace, under which nobody else can
    /// use, renew or withdraw it. Call [`OpenInvite::accept`] with the transaction next.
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
            OpenInvite::find(&mut conn, token).await?
        };
        let mut tx = match self.write_as_invitee(seen.workspace).await {
            // Deleted just now, and its invites with it.
            Err(DbError::Refused(Refusal::NO_WORKSPACE)) => {
                return Err(Refusal::LINK_INVALID.into());
            }
            tx => tx?,
        };
        let invite = OpenInvite::find(tx.conn(), token).await?;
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
                let user = still_signed_in(tx.conn(), session).await?;
                invite.accept(tx, user).await?
            }
            Invitee::New { account, session } => {
                let user = insert_account(tx.conn(), account).await?;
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
