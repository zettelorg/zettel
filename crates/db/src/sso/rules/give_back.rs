//! Taking back all that rules gave somebody, whatever their groups are: for whoever disconnects their account. No rule
//! would ever look at them again, and they would keep it for good.

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{
    ApiErrorCode, GroupEffect, GroupFill, GroupId, GroupName, GroupRule, Loss, ProviderGift,
    UserId, WorkspaceId, WorkspaceName, WorkspaceRole, WorkspaceSlug,
};

use super::decide::{Given, highest};
use crate::codec::decode;
use crate::identity::locks::lock_own_account;
use crate::once::Unnamed;
use crate::tenancy::{finish_people, has_other_owners, take_from_group, take_out};
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Readers, Refusal, SessionPrincipal, WorkspaceAudit};

pub(in crate::sso) const LAST_OWNER_FIRST: Refusal = Refusal::new(
    ApiErrorCode::LastOwner,
    "this would leave a workspace without an owner: make somebody else an owner there first",
);

/// What rules have given somebody in one workspace.
#[derive(Debug)]
pub(in crate::sso) struct Held {
    pub(in crate::sso) workspace: WorkspaceId,
    slug: WorkspaceSlug,
    name: WorkspaceName,
    role: WorkspaceRole,
    /// Whether nobody else owns the workspace.
    is_last_owner: bool,
    /// What let them in. Nothing for a member by hand who is in a group by a rule.
    given: Vec<Given>,
    /// The groups that a rule put them in, and because of which group of the provider.
    seats: Vec<(GroupId, GroupName, String)>,
}

#[derive(sqlx::FromRow)]
struct HeldRow {
    id: Uuid,
    slug: String,
    name: String,
    role: String,
    is_last_owner: bool,
    groups: Vec<String>,
    roles: Vec<String>,
    follows: Vec<bool>,
    seat_ids: Vec<Uuid>,
    seat_names: Vec<String>,
    seat_groups: Vec<String>,
}

impl TryFrom<HeldRow> for Held {
    type Error = DbError;

    fn try_from(row: HeldRow) -> Result<Self, DbError> {
        let given = row.groups.into_iter().zip(row.roles).zip(row.follows);
        let given = given.map(|((group, role), follows)| {
            Ok(Given {
                group,
                role: decode(role.as_str())?,
                effect: if follows {
                    GroupEffect::Follow
                } else {
                    GroupEffect::Add
                },
            })
        });
        let seats = row.seat_ids.into_iter().zip(row.seat_names);
        let seats = seats.zip(row.seat_groups);
        let seats = seats.map(|((id, name), group)| Ok((GroupId(id), decode(name)?, group)));
        Ok(Self {
            workspace: WorkspaceId(row.id),
            slug: decode(row.slug)?,
            name: decode(row.name)?,
            role: decode(row.role.as_str())?,
            is_last_owner: row.is_last_owner,
            given: given.collect::<Result<_, DbError>>()?,
            seats: seats.collect::<Result<_, DbError>>()?,
        })
    }
}

impl Held {
    /// Whether giving it back would leave the workspace without an owner. Rules make nobody an owner, but let in
    /// somebody who made themselves one when there was no other.
    pub(in crate::sso) fn is_needed(&self) -> bool {
        !self.given.is_empty() && self.is_last_owner
    }

    pub(in crate::sso) fn into_gift(self) -> ProviderGift {
        let loss = if self.is_needed() {
            Loss::LastOwner
        } else if !self.given.is_empty() {
            Loss::Workspace
        } else {
            let names = self.seats.into_iter().map(|(_, name, _)| name);
            Loss::Groups {
                // The groups of a workspace are not for guests: see `Db::groups`.
                names: names.filter(|_| self.role > WorkspaceRole::Guest).collect(),
            }
        };
        ProviderGift {
            workspace: self.name,
            loss,
        }
    }
}

/// All of it, by the names of the workspaces, or what there is in one.
pub(in crate::sso) async fn held(
    conn: &mut PgConnection,
    user: UserId,
    workspace: Option<WorkspaceId>,
) -> Result<Vec<Held>, DbError> {
    let rows: Vec<HeldRow> = sqlx::query_as(concat!(
        "SELECT w.id, w.slug, w.name, m.role,
                m.role = 'owner' AND NOT ",
        has_other_owners!("m.workspace_id", "m.user_id"),
        " AS is_last_owner,
                r.groups, r.roles, r.follows, s.seat_ids, s.seat_names, s.seat_groups
           FROM memberships m JOIN workspaces w ON w.id = m.workspace_id AND w.deleted_at IS NULL
          CROSS JOIN LATERAL (
            SELECT coalesce(array_agg(r.provider_group ORDER BY r.provider_group), '{}') AS groups,
                   coalesce(array_agg(r.role ORDER BY r.provider_group), '{}') AS roles,
                   coalesce(array_agg(r.follows ORDER BY r.provider_group), '{}') AS follows
              FROM membership_rules r
             WHERE r.workspace_id = m.workspace_id AND r.user_id = m.user_id
          ) AS r
          CROSS JOIN LATERAL (
            SELECT coalesce(array_agg(g.id ORDER BY lower(g.name)), '{}') AS seat_ids,
                   coalesce(array_agg(g.name ORDER BY lower(g.name)), '{}') AS seat_names,
                   coalesce(array_agg(gm.provider_group ORDER BY lower(g.name)), '{}') AS seat_groups
              FROM group_members gm
              JOIN groups g ON g.workspace_id = gm.workspace_id AND g.id = gm.group_id
             WHERE gm.workspace_id = m.workspace_id AND gm.user_id = m.user_id
               AND gm.provider_group IS NOT NULL
          ) AS s
          WHERE m.user_id = $1 AND ($2::uuid IS NULL OR w.id = $2)
            AND (cardinality(r.groups) > 0 OR cardinality(s.seat_ids) > 0)
          ORDER BY lower(w.name), w.id"
    ))
    .bind(user.0)
    .bind(workspace.map(|workspace| workspace.0))
    .fetch_all(conn)
    .await?;
    rows.into_iter().map(Held::try_from).collect()
}

impl Db {
    /// Takes back what rules gave the caller in one workspace, with the functions that also run when they leave
    /// their groups at the provider.
    ///
    /// Refuses as [`LAST_OWNER_FIRST`] if nobody else owns the workspace, and as [`Refusal::SIGN_IN_FIRST`] if the
    /// session has ended meanwhile.
    pub(in crate::sso) async fn give_back(
        &self,
        principal: &SessionPrincipal,
        workspace: WorkspaceId,
    ) -> Result<(), DbError> {
        retry(|| self.give_back_once(principal, workspace)).await
    }

    async fn give_back_once(
        &self,
        principal: &SessionPrincipal,
        workspace: WorkspaceId,
    ) -> Result<(), DbError> {
        let user = principal.user_id();
        let tx = self.write_as_invitee(workspace, Unnamed::Disconnecting);
        let mut tx = match tx.await {
            Err(DbError::Refused(Refusal::NO_WORKSPACE)) => return Ok(()),
            tx => tx?,
        };
        lock_own_account(tx.conn(), principal).await?;
        let Some(held) = held(tx.conn(), user, Some(workspace)).await?.pop() else {
            return Ok(());
        };
        if held.is_needed() {
            return Err(LAST_OWNER_FIRST.into());
        }
        let mut tx = tx.go_on_as(user).await?;
        held.take(&mut tx, user).await?;
        finish_people(&mut tx, Some(Readers::People(vec![user]))).await?;
        tx.commit().await
    }
}

impl Held {
    async fn take(&self, tx: &mut WorkspaceTx, user: UserId) -> Result<(), DbError> {
        let workspace = &self.slug;
        if let Some(given) = highest(&self.given) {
            take_out(tx, user).await?;
            let rule = &GroupRule {
                group: given.group.clone(),
                workspace: workspace.clone(),
                role: given.role,
                effect: given.effect,
            };
            // The places in groups went with the membership.
            return tx
                .audit(&WorkspaceAudit::MemberDisconnected { user, rule })
                .await;
        }
        for (id, name, group) in &self.seats {
            take_from_group(tx, *id, user).await?;
            let rule = &GroupFill {
                group: group.clone(),
                workspace: workspace.clone(),
                fills: name.clone(),
            };
            tx.audit(&WorkspaceAudit::GroupMemberDisconnected { user, rule })
                .await?;
        }
        Ok(())
    }
}
