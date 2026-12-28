//! Joining a workspace with an invite.

use sqlx::PgConnection;
use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    AccessLevel, InstanceRole, InviteGrant, InviteId, InvitePreview, InviteToken, InviteViewer,
    Made, UserId, WorkspaceId, WorkspaceRole, WorkspaceSummary,
};

use super::invites::invite_grant;
use super::workspaces::summary;
use crate::access::{can_be_accepted, share_at_least};
use crate::codec::decode;
use crate::identity::insert_account;
use crate::identity::locks::lock_enabled;
use crate::identity::sessions::insert_session;
use crate::once::By;
use crate::scope::hold_session;
use crate::write::{LockedTx, WorkspaceTx, retry};
use crate::{
    Db, DbError, NamedChange, NewAccount, NewSession, Refusal, SecretHash, SessionPrincipal,
};

/// Who accepts an invite.
#[derive(Debug, Clone, Copy)]
pub enum Invitee<'a> {
    /// Somebody who is signed in. An API token cannot accept for them.
    Current(&'a SessionPrincipal),
    /// Somebody new, who is signed in with `session` afterwards.
    New {
        account: NewAccount<'a>,
        session: NewSession<'a>,
        change: Option<NamedChange>,
    },
}

/// The invite whose link holds the secret with the hash `$1`, while it works: it is neither used nor
/// expired, and whoever made it could still make it now. That is an admin for the workspace; for a page
/// it is somebody with full access to it, which [`require_page`] asks about.
macro_rules! usable_invite {
    ($columns:literal, $joins:literal, $lock:literal) => {
        concat!(
            "SELECT ",
            $columns,
            " FROM invites i
                JOIN workspaces w ON w.id = i.workspace_id
                JOIN users c ON c.id = i.created_by AND c.disabled_at IS NULL
                JOIN memberships m ON m.workspace_id = i.workspace_id AND m.user_id = i.created_by
                 AND (i.page_id IS NOT NULL OR m.role IN ('owner', 'admin')) ",
            $joins,
            " WHERE i.token_sha256 = $1 AND i.accepted_at IS NULL AND i.expires_at > now() ",
            $lock
        )
    };
}

/// Whether there is such an invite. Decides nothing, because nothing is locked.
const LOOK: &str = usable_invite!(
    "i.workspace_id, i.id, i.created_by, i.role, i.page_id, i.level",
    "",
    ""
);

/// The invite, for use. The lock of the workspace is held, and the account of whoever made the invite is
/// locked here: it cannot be disabled before the transaction ends, however long that waits for something
/// else. Nothing else that this reads can change without the lock of the workspace, except that a
/// password reset of the maker deletes the invite.
///
/// This waits for such a reset, but may still find the invite: after the wait Postgres reads the locked
/// row again, and no other. [`OpenInvite::accept`] is what notices.
const CLAIM: &str = usable_invite!(
    "i.workspace_id, i.id, i.created_by, i.role, i.page_id, i.level",
    "",
    "FOR SHARE OF c"
);

#[derive(sqlx::FromRow)]
struct OpenInviteRow {
    workspace_id: Uuid,
    id: Uuid,
    created_by: Uuid,
    role: String,
    page_id: Option<Uuid>,
    level: Option<i16>,
}

impl OpenInviteRow {
    fn grant(&self) -> Result<InviteGrant, DbError> {
        invite_grant(&self.role, self.page_id, self.level)
    }
}

/// The half of [`usable_invite`] that takes a statement of its own: an invite to a page works only while
/// its maker has full access to the page, and the page is not in the trash.
async fn require_page(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
    maker: UserId,
    grant: InviteGrant,
) -> Result<(), DbError> {
    let is_good = match grant {
        InviteGrant::Workspace { .. } => true,
        InviteGrant::Page { page_id, .. } => {
            can_be_accepted(conn, workspace, maker, page_id).await?
        }
    };
    if is_good {
        Ok(())
    } else {
        Err(Refusal::LINK_INVALID.into())
    }
}

/// An invite that was found to work while the lock of its workspace was held. Whoever has it also has
/// that [`LockedTx`]. Only [`OpenInvite::accept`] makes sure that it is still there (see [`CLAIM`]), so
/// commit nothing that rests on it before that.
#[derive(Debug)]
pub(crate) struct OpenInvite {
    workspace: WorkspaceId,
    id: InviteId,
    maker: UserId,
    grant: InviteGrant,
}

impl OpenInvite {
    /// Runs [`LOOK`] or [`CLAIM`].
    async fn find(
        conn: &mut PgConnection,
        statement: &'static str,
        token: &SecretHash<InviteToken>,
    ) -> Result<Self, DbError> {
        let row: Option<OpenInviteRow> = sqlx::query_as(statement)
            .bind(token.as_bytes())
            .fetch_optional(&mut *conn)
            .await?;
        let row = row.ok_or(Refusal::LINK_INVALID)?;
        let found = Self {
            workspace: WorkspaceId(row.workspace_id),
            id: InviteId(row.id),
            maker: UserId(row.created_by),
            grant: row.grant()?,
        };
        require_page(conn, found.workspace, found.maker, found.grant).await?;
        Ok(found)
    }

    /// Uses the invite up and gives `user` what it is for, in the transaction it was opened in.
    ///
    /// For the workspace, that makes them a member. Refuses one who is as [`Refusal::ALREADY_A_MEMBER`].
    /// The transaction is gone then, so the invite stays open. For a page, it makes them a guest unless
    /// they are in the workspace already, whatever their role, and shares the page with them.
    ///
    /// Refuses as [`Refusal::LINK_INVALID`] an invite that is gone: a password reset of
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
        match self.grant {
            InviteGrant::Workspace { role } => tx.join(user, role.into()).await,
            InviteGrant::Page { page_id, level } => {
                let tx = match tx.role_of(user).await? {
                    Some(_) => tx,
                    None => tx.join(user, WorkspaceRole::Guest).await?.hand_over(),
                };
                // In the name of whoever made the invite, so the same rules apply as if they shared the
                // page now.
                let mut tx = tx.go_on_as(self.maker).await?;
                let mut page = tx.live_page(page_id, AccessLevel::Full).await?;
                share_at_least(&mut tx, &mut page, user, level.into()).await?;
                tx.hand_over().go_on_as(user).await
            }
        }
    }
}

#[derive(sqlx::FromRow)]
struct PreviewRow {
    #[sqlx(flatten)]
    invite: OpenInviteRow,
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
            grant: row.invite.grant()?.into(),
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
        let mut conn = self.pool.acquire().await?;
        let row: Option<PreviewRow> = sqlx::query_as(usable_invite!(
            "i.workspace_id, i.id, i.created_by, i.role, i.page_id, i.level, i.expires_at,
             w.name AS workspace_name, w.slug AS workspace_slug,
             c.display_name AS invited_by, v.display_name AS viewer_name,
             vm.user_id IS NOT NULL AS is_member",
            "LEFT JOIN users v ON v.id = $2
             LEFT JOIN memberships vm ON vm.workspace_id = i.workspace_id AND vm.user_id = v.id",
            ""
        ))
        .bind(token.as_bytes())
        .bind(viewer.map(|viewer| viewer.user_id().0))
        .fetch_optional(&mut *conn)
        .await?;
        let row = row.ok_or(Refusal::LINK_INVALID)?;
        let invite = &row.invite;
        let grant = invite.grant()?;
        let (workspace, maker) = (WorkspaceId(invite.workspace_id), UserId(invite.created_by));
        require_page(&mut conn, workspace, maker, grant).await?;
        row.try_into()
    }

    /// Finds an invite by its link and takes the lock of its workspace, under which nobody else can
    /// use, renew or revoke it. Only a password reset of its maker can still end it. Call
    /// [`OpenInvite::accept`] with the transaction next.
    ///
    /// Refuses a link that does not work as [`Refusal::LINK_INVALID`], whatever the reason.
    pub(crate) async fn open_invite(
        &self,
        token: &SecretHash<InviteToken>,
        by: impl Into<By>,
    ) -> Result<(LockedTx, OpenInvite), DbError> {
        // Before the lock, so that a link that does not work holds nobody up. The connection goes
        // back at once: waiting for the lock must not take one.
        let seen = {
            let mut conn = self.pool.acquire().await?;
            OpenInvite::find(&mut conn, LOOK, token).await?
        };
        let mut tx = match self.write_as_invitee(seen.workspace, by).await {
            // Deleted just now, and its invites with it.
            Err(DbError::Refused(Refusal::NO_WORKSPACE)) => {
                return Err(Refusal::LINK_INVALID.into());
            }
            tx => tx?,
        };
        let invite = OpenInvite::find(tx.conn(), CLAIM, token).await?;
        Ok((tx, invite))
    }

    /// Joins the workspace of an invite, or gets access to its page, and signs a new account in.
    ///
    /// Hashing a password is slow, so call [`Db::preview_invite`] before that for a new account: a
    /// made-up link then costs nothing. Whether the invite works is checked again here.
    ///
    /// # Errors
    ///
    /// [`Refusal::LINK_INVALID`] for a link that does not work, [`Refusal::ALREADY_A_MEMBER`] for one to
    /// the workspace,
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
        let by = match invitee {
            Invitee::Current(session) => By::from(session),
            Invitee::New { change, .. } => By::Holder(change),
        };
        let (mut tx, invite) = self.open_invite(token, by).await?;
        let mut tx = match invitee {
            Invitee::Current(session) => {
                // Joining may change the account, whose row comes before its sessions.
                lock_enabled(tx.conn(), session.user_id()).await?;
                hold_session(tx.conn(), invite.workspace, session.session_id()).await?;
                invite.accept(tx, session.user_id()).await?
            }
            Invitee::New {
                account, session, ..
            } => {
                let user = insert_account(tx.conn(), account, InstanceRole::User).await?;
                tx.is_by(user).await?;
                let mut tx = invite.accept(tx, user).await?;
                insert_session(tx.conn(), user, session).await?;
                tx
            }
        };
        let scope = tx.scope().clone();
        let joined = summary(tx.conn(), &scope).await?;
        tx.tell_made(Made::Workspace {
            workspace_id: joined.id,
        });
        tx.commit().await?;
        Ok(joined)
    }
}
