//! The caller is demoted while their request waits for the lock of the workspace. Their role at the
//! start of the request must not count.

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::{
    AccessListId, ApiErrorCode, ApiTokenSecret, GroupId, GroupName, InviteId, InviteLabel,
    InviteLifetime, InviteRole, NewApiToken, NewInvite, TakeoverReason, TokenLifetime, TokenName,
    TokenScope, UserId, WorkspaceName, WorkspaceRole, WorkspaceSlug,
};
use zettel_db::{Db, Scope};
use zettel_test_support::fixtures::{PageWorld, World};

use super::invites::link;
use super::{EVERYWHERE, code, tenant_rows, until_waiting};
use crate::access::new_space;
use crate::support::{scope, world};

/// Everything in a workspace that takes a role above member.
#[derive(Debug, Clone, Copy)]
enum Operation {
    Rename,
    Delete,
    ChangeRole,
    RemoveMember,
    CreateGroup,
    RenameGroup,
    DeleteGroup,
    AddToGroup,
    RemoveFromGroup,
    CreateInvite,
    RenewInvite,
    RevokeInvite,
    CreateAdminToken,
    CreateSpace,
    TakeOver,
}

const ALL: [Operation; 15] = [
    Operation::Rename,
    Operation::Delete,
    Operation::ChangeRole,
    Operation::RemoveMember,
    Operation::CreateGroup,
    Operation::RenameGroup,
    Operation::DeleteGroup,
    Operation::AddToGroup,
    Operation::RemoveFromGroup,
    Operation::CreateInvite,
    Operation::RenewInvite,
    Operation::RevokeInvite,
    Operation::CreateAdminToken,
    Operation::CreateSpace,
    Operation::TakeOver,
];

/// What the operations are done to. Every id exists.
#[derive(Debug, Clone, Copy)]
struct Targets {
    group: GroupId,
    invite: InviteId,
    member: UserId,
    guest: UserId,
    orphaned: AccessListId,
}

impl Targets {
    fn of(world: &World, pages: &PageWorld) -> Self {
        Self {
            group: world.a.group,
            invite: world.a.invite,
            member: world.a.member.id,
            guest: world.a.guest.id,
            orphaned: pages.orphaned_list,
        }
    }
}

impl Operation {
    /// The highest role that is not enough.
    fn too_low(self) -> WorkspaceRole {
        match self {
            Self::Delete => WorkspaceRole::Admin,
            Self::Rename
            | Self::ChangeRole
            | Self::RemoveMember
            | Self::CreateGroup
            | Self::RenameGroup
            | Self::DeleteGroup
            | Self::AddToGroup
            | Self::RemoveFromGroup
            | Self::CreateInvite
            | Self::RenewInvite
            | Self::RevokeInvite
            | Self::CreateAdminToken
            | Self::CreateSpace
            | Self::TakeOver => WorkspaceRole::Member,
        }
    }

    async fn run(self, db: &Db, by: &Scope, on: Targets) -> Result<Option<ApiErrorCode>> {
        let group_name = GroupName::try_from("Other".to_owned())?;
        Ok(match self {
            Self::Rename => {
                let name = WorkspaceName::try_from("Other".to_owned())?;
                code(db.rename_workspace(by, &name).await)
            }
            Self::Delete => {
                let slug = WorkspaceSlug::try_from("a".to_owned())?;
                code(db.delete_workspace(by, &slug).await)
            }
            Self::ChangeRole => code(db.change_role(by, on.member, WorkspaceRole::Guest).await),
            Self::RemoveMember => code(db.remove_member(by, on.member).await),
            Self::CreateGroup => code(db.create_group(by, &group_name).await),
            Self::RenameGroup => code(db.rename_group(by, on.group, &group_name).await),
            Self::DeleteGroup => code(db.delete_group(by, on.group).await),
            Self::AddToGroup => code(db.add_group_member(by, on.group, on.guest).await),
            Self::RemoveFromGroup => code(db.remove_group_member(by, on.group, on.member).await),
            Self::CreateInvite => {
                let new = NewInvite {
                    role: InviteRole::Admin,
                    label: InviteLabel::try_from(String::new())?,
                    lifetime: InviteLifetime::Day,
                };
                code(db.create_invite(by, &new, &link(1)).await)
            }
            Self::RenewInvite => code(db.renew_invite_link(by, on.invite, &link(1)).await),
            Self::RevokeInvite => code(db.revoke_invite(by, on.invite).await),
            Self::CreateAdminToken => {
                let new = NewApiToken {
                    name: TokenName::try_from("All".to_owned())?,
                    scope: TokenScope::Admin,
                    reach: EVERYWHERE,
                    lifetime: TokenLifetime::Week,
                };
                let secret = ApiTokenSecret::from_bytes(&[1; 32]);
                code(db.create_api_token(by, &new, &secret).await)
            }
            Self::CreateSpace => {
                let new = new_space("Other", None)?;
                code(db.create_space(by, &new).await)
            }
            Self::TakeOver => {
                let reason = TakeoverReason::try_from("Nobody is left".to_owned())?;
                code(db.take_over(by, on.orphaned, &reason).await)
            }
        })
    }
}

#[tokio::test]
async fn somebody_who_is_demoted_while_they_wait_is_refused() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let on = Targets::of(&world, &pages);
    let set_role = "UPDATE memberships SET role = $3 WHERE workspace_id = $1 AND user_id = $2";
    for operation in ALL {
        let by = scope(&db, &world.a.owner, world.a.id).await?;
        assert_eq!(by.shown_role(), WorkspaceRole::Owner);
        let mut lock = test_db.pool().begin().await?;
        sqlx::query("SELECT 1 FROM workspaces WHERE id = $1 FOR NO KEY UPDATE")
            .bind(world.a.id.0)
            .execute(&mut *lock)
            .await?;
        let mut running = JoinSet::new();
        let handle = db.clone();
        running.spawn(async move { operation.run(&handle, &by, on).await });
        until_waiting(&test_db, 1).await?;
        sqlx::query(set_role)
            .bind(world.a.id.0)
            .bind(world.a.owner.id.0)
            .bind(operation.too_low().as_str())
            .execute(&mut *lock)
            .await?;
        lock.commit().await?;
        let before = tenant_rows(&test_db, world.a.id).await;
        let refused = running.join_next().await.context("no task")???;
        assert_eq!(refused, Some(ApiErrorCode::Forbidden), "{operation:?}");
        let after = tenant_rows(&test_db, world.a.id).await?;
        assert_eq!(after, before?, "{operation:?} changed something");
        sqlx::query(set_role)
            .bind(world.a.id.0)
            .bind(world.a.owner.id.0)
            .bind("owner")
            .execute(test_db.pool())
            .await?;
    }
    test_db.close().await
}
