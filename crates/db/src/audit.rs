//! The audit logs: one per workspace, and one for the server.
//!
//! An entry is an enum, not free text, so nobody can write a page's title into a log that admins
//! read. The names in it are the ones admins gave.

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{
    AccessListId, ApiTokenId, AuditAction, AuditEntryId, GroupId, GroupName, InviteId, InviteRole,
    SpaceId, SpaceName, TakeoverReason, TokenScope, UserId, WorkspaceId, WorkspaceName,
    WorkspaceRole,
};

use crate::DbError;

/// Something that happened in a workspace.
#[derive(Debug, Clone, Copy)]
pub enum WorkspaceAudit<'a> {
    WorkspaceRenamed {
        to: &'a WorkspaceName,
    },
    MemberJoined {
        user: UserId,
        role: WorkspaceRole,
    },
    MemberRoleChanged {
        user: UserId,
        from: WorkspaceRole,
        to: WorkspaceRole,
    },
    MemberRemoved {
        user: UserId,
    },
    MemberLeft {
        user: UserId,
    },
    OwnerRecovered {
        user: UserId,
    },
    GroupCreated {
        group: GroupId,
        name: &'a GroupName,
    },
    GroupRenamed {
        group: GroupId,
        to: &'a GroupName,
    },
    GroupDeleted {
        group: GroupId,
        name: &'a GroupName,
    },
    GroupMemberAdded {
        user: UserId,
        group: &'a GroupName,
    },
    GroupMemberRemoved {
        user: UserId,
        group: &'a GroupName,
    },
    InviteCreated {
        invite: InviteId,
        role: InviteRole,
    },
    InviteLinkRenewed {
        invite: InviteId,
    },
    InviteRevoked {
        invite: InviteId,
    },
    TokenCreated {
        token: ApiTokenId,
        scope: TokenScope,
    },
    TokenRevoked {
        token: ApiTokenId,
    },
    SpaceCreated {
        space: SpaceId,
        name: &'a SpaceName,
    },
    SpaceDeleted {
        space: SpaceId,
        name: &'a SpaceName,
    },
    SpaceAccessChanged {
        space: SpaceId,
    },
    AccessTakenOver {
        list: AccessListId,
        reason: &'a TakeoverReason,
    },
}

/// Something that happened to accounts or to whole workspaces.
#[derive(Debug, Clone, Copy)]
pub enum InstanceAudit<'a> {
    InstanceClaimed {
        by: UserId,
    },
    WorkspaceCreated {
        workspace: WorkspaceId,
        name: &'a WorkspaceName,
    },
    WorkspaceDeleted {
        workspace: WorkspaceId,
        name: &'a WorkspaceName,
    },
    UserDisabled {
        user: UserId,
    },
    UserEnabled {
        user: UserId,
    },
    UserMadeAdmin {
        user: UserId,
    },
    UserAdminRemoved {
        user: UserId,
    },
    ResetLinkCreated {
        user: UserId,
    },
    PasswordReset {
        user: UserId,
    },
    /// By signing in through the provider.
    SsoAccountCreated {
        user: UserId,
    },
    SsoConnected {
        user: UserId,
    },
    SsoDisconnected {
        user: UserId,
    },
    /// The provider says that the person is in the group of admins, and did not say so before.
    SsoAdminGranted {
        user: UserId,
    },
    SsoAdminRevoked {
        user: UserId,
    },
}

/// Who did it. Not to be mixed up with the account it was done to, which is in the entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Actor {
    Account(UserId),
    /// Someone with access to the machine.
    CommandLine,
}

impl Actor {
    fn id(self) -> Option<Uuid> {
        match self {
            Self::Account(user) => Some(user.0),
            Self::CommandLine => None,
        }
    }
}

/// The columns both logs share.
pub(crate) struct Line {
    pub(crate) action: AuditAction,
    pub(crate) subject: Uuid,
    pub(crate) detail: Option<String>,
}

fn line(action: AuditAction, subject: Uuid) -> Line {
    Line {
        action,
        subject,
        detail: None,
    }
}

fn detailed(action: AuditAction, subject: Uuid, detail: &str) -> Line {
    Line {
        detail: Some(detail.to_owned()),
        ..line(action, subject)
    }
}

impl WorkspaceAudit<'_> {
    /// What to write. `WorkspaceTx::audit` does the writing, because only a transaction knows who is
    /// behind it.
    pub(crate) fn line(&self, workspace: WorkspaceId) -> Line {
        use AuditAction as A;
        match *self {
            Self::WorkspaceRenamed { to } => {
                detailed(A::WorkspaceRenamed, workspace.0, to.as_str())
            }
            Self::MemberJoined { user, role } => detailed(A::MemberJoined, user.0, role.as_str()),
            Self::MemberRoleChanged { user, from, to } => {
                let change = format!("{} → {}", from.as_str(), to.as_str());
                detailed(A::MemberRoleChanged, user.0, &change)
            }
            Self::MemberRemoved { user } => line(A::MemberRemoved, user.0),
            Self::MemberLeft { user } => line(A::MemberLeft, user.0),
            Self::OwnerRecovered { user } => line(A::OwnerRecovered, user.0),
            Self::GroupCreated { group, name } => detailed(A::GroupCreated, group.0, name.as_str()),
            Self::GroupRenamed { group, to } => detailed(A::GroupRenamed, group.0, to.as_str()),
            Self::GroupDeleted { group, name } => detailed(A::GroupDeleted, group.0, name.as_str()),
            Self::GroupMemberAdded { user, group } => {
                detailed(A::GroupMemberAdded, user.0, group.as_str())
            }
            Self::GroupMemberRemoved { user, group } => {
                detailed(A::GroupMemberRemoved, user.0, group.as_str())
            }
            Self::InviteCreated { invite, role } => {
                detailed(A::InviteCreated, invite.0, role.as_str())
            }
            Self::InviteLinkRenewed { invite } => line(A::InviteLinkRenewed, invite.0),
            Self::InviteRevoked { invite } => line(A::InviteRevoked, invite.0),
            Self::TokenCreated { token, scope } => {
                detailed(A::TokenCreated, token.0, scope.as_str())
            }
            Self::TokenRevoked { token } => line(A::TokenRevoked, token.0),
            Self::SpaceCreated { space, name } => detailed(A::SpaceCreated, space.0, name.as_str()),
            Self::SpaceDeleted { space, name } => detailed(A::SpaceDeleted, space.0, name.as_str()),
            Self::SpaceAccessChanged { space } => line(A::SpaceAccessChanged, space.0),
            Self::AccessTakenOver { list, reason } => {
                detailed(A::AccessTakenOver, list.0, reason.as_str())
            }
        }
    }
}

impl InstanceAudit<'_> {
    /// Writes the entry to the server's log, in the transaction it is about.
    pub(crate) async fn record(
        &self,
        conn: &mut PgConnection,
        actor: Actor,
    ) -> Result<(), DbError> {
        let line = self.line();
        sqlx::query(
            "INSERT INTO instance_audit_log (id, actor_id, action, subject_id, detail)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(AuditEntryId::generate().0)
        .bind(actor.id())
        .bind(line.action.as_str())
        .bind(line.subject)
        .bind(line.detail)
        .execute(conn)
        .await?;
        Ok(())
    }

    fn line(&self) -> Line {
        use AuditAction as A;
        match *self {
            Self::InstanceClaimed { by } => line(A::InstanceClaimed, by.0),
            Self::WorkspaceCreated { workspace, name } => {
                detailed(A::WorkspaceCreated, workspace.0, name.as_str())
            }
            Self::WorkspaceDeleted { workspace, name } => {
                detailed(A::WorkspaceDeleted, workspace.0, name.as_str())
            }
            Self::UserDisabled { user } => line(A::UserDisabled, user.0),
            Self::UserEnabled { user } => line(A::UserEnabled, user.0),
            Self::UserMadeAdmin { user } => line(A::UserMadeAdmin, user.0),
            Self::UserAdminRemoved { user } => line(A::UserAdminRemoved, user.0),
            Self::ResetLinkCreated { user } => line(A::ResetLinkCreated, user.0),
            Self::PasswordReset { user } => line(A::PasswordReset, user.0),
            Self::SsoAccountCreated { user } => line(A::SsoAccountCreated, user.0),
            Self::SsoConnected { user } => line(A::SsoConnected, user.0),
            Self::SsoDisconnected { user } => line(A::SsoDisconnected, user.0),
            Self::SsoAdminGranted { user } => line(A::SsoAdminGranted, user.0),
            Self::SsoAdminRevoked { user } => line(A::SsoAdminRevoked, user.0),
        }
    }
}
