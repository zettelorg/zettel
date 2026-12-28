//! Groups of members.

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{
    AfterGroup, ApiErrorCode, Grantee, Group, GroupFilling, GroupId, GroupName, Made, UserId,
    WorkspaceId, WorkspaceRole,
};

use super::members::NO_MEMBER;
use super::{commit_people, read_all};
use crate::access::{held, readers_of, stamp};
use crate::approval::{Named, Turn};
use crate::codec::decode;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Readers, Refusal, Scope, WorkspaceAudit};

/// How many groups a workspace may have, because they are all sent in one answer.
const MOST_GROUPS: i64 = 200;

const TOO_MANY: Refusal =
    Refusal::new(ApiErrorCode::Conflict, "a workspace has at most 200 groups");

pub(crate) const NO_GROUP: Refusal = Refusal::new(ApiErrorCode::NotFound, "no such group");

/// For a group that a rule in the settings of the server fills, which finds it by its name. Whoever was put in by hand
/// would stay when the provider says otherwise.
const FILLED: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "a group of the sign-in provider fills this group, so nobody can rename or delete it here, or add somebody",
);

/// Groups of the workspace `$1`, with their members.
macro_rules! groups {
    ($rest:literal) => {
        concat!(
            "SELECT g.id, g.name, ARRAY(
                 SELECT m.user_id FROM group_members m
                  WHERE m.workspace_id = g.workspace_id AND m.group_id = g.id
                  ORDER BY m.user_id) AS member_ids,
                 ARRAY(
                 SELECT m.user_id FROM group_members m
                  WHERE m.workspace_id = g.workspace_id AND m.group_id = g.id
                    AND m.provider_group IS NULL
                  ORDER BY m.user_id) AS by_hand_ids,
                 EXISTS (
                 SELECT 1 FROM sso_group_rules r JOIN workspaces w ON w.slug = r.workspace_slug
                  WHERE w.id = g.workspace_id AND r.group_name = g.name) AS is_filled
               FROM groups g WHERE g.workspace_id = $1 ",
            $rest
        )
    };
}

#[derive(sqlx::FromRow)]
struct GroupRow {
    id: Uuid,
    name: String,
    member_ids: Vec<Uuid>,
    by_hand_ids: Vec<Uuid>,
    is_filled: bool,
}

impl TryFrom<GroupRow> for Group {
    type Error = DbError;

    fn try_from(row: GroupRow) -> Result<Self, DbError> {
        let users = |ids: Vec<Uuid>| ids.into_iter().map(UserId).collect();
        Ok(Self {
            id: GroupId(row.id),
            name: decode(row.name)?,
            member_ids: users(row.member_ids),
            filling: if row.is_filled {
                GroupFilling::Provider {
                    by_hand_ids: users(row.by_hand_ids),
                }
            } else {
                GroupFilling::People
            },
        })
    }
}

async fn group(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
    id: GroupId,
) -> Result<Group, DbError> {
    let row: Option<GroupRow> = sqlx::query_as(groups!("AND g.id = $2"))
        .bind(workspace.0)
        .bind(id.0)
        .fetch_optional(conn)
        .await?;
    row.ok_or(NO_GROUP)?.try_into()
}

/// Refuses a change by hand as [`FILLED`].
fn require_by_people(group: &Group) -> Result<(), Refusal> {
    match group.filling {
        GroupFilling::People => Ok(()),
        GroupFilling::Provider { .. } => Err(FILLED),
    }
}

/// What is to come for somebody who is taken out of the group.
fn after(group: &Group) -> AfterGroup {
    match group.filling {
        GroupFilling::People => AfterGroup::StaysOut,
        GroupFilling::Provider { .. } => AfterGroup::MayComeBack,
    }
}

/// Puts the member `user` in a group, because of a group of the provider or by hand. `false` if they are in it.
///
/// Whoever calls it has decided under the workspace's lock that it may be, writes the log and ends as it is said at
/// [`super::give_role`].
pub(crate) async fn put_in_group(
    tx: &mut WorkspaceTx,
    group: GroupId,
    user: UserId,
    provider_group: Option<&str>,
) -> Result<bool, DbError> {
    let added = sqlx::query(
        "INSERT INTO group_members (workspace_id, group_id, user_id, provider_group)
         VALUES ($1, $2, $3, $4) ON CONFLICT (workspace_id, group_id, user_id) DO NOTHING",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(group.0)
    .bind(user.0)
    .bind(provider_group)
    .execute(tx.conn())
    .await?;
    Ok(added.rows_affected() > 0)
}

/// Takes `user` out of a group. `false` if they are not in it. For whoever calls it the same holds as for
/// [`put_in_group`].
pub(crate) async fn take_from_group(
    tx: &mut WorkspaceTx,
    group: GroupId,
    user: UserId,
) -> Result<bool, DbError> {
    let before = held(tx).await?;
    let removed = sqlx::query(
        "DELETE FROM group_members WHERE workspace_id = $1 AND group_id = $2 AND user_id = $3",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(group.0)
    .bind(user.0)
    .execute(tx.conn())
    .await?;
    if removed.rows_affected() == 0 {
        return Ok(false);
    }
    stamp(tx, before, Some(user)).await?;
    Ok(true)
}

impl Db {
    /// The groups of the workspace, by name.
    ///
    /// # Errors
    ///
    /// `forbidden` for a guest. Otherwise fails if the query fails.
    pub async fn groups(&self, scope: &Scope) -> Result<Vec<Group>, DbError> {
        scope.require(WorkspaceRole::Member)?;
        let rows: Vec<GroupRow> = sqlx::query_as(groups!("ORDER BY lower(g.name), g.id"))
            .bind(scope.workspace_id().0)
            .fetch_all(&self.pool)
            .await?;
        read_all(rows)
    }

    /// Starts a write to one group, by an admin.
    async fn write_in_group(
        &self,
        scope: &Scope,
        id: GroupId,
    ) -> Result<(WorkspaceTx, Group), DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.require(WorkspaceRole::Admin)?;
        let group = group(tx.conn(), scope.workspace_id(), id).await?;
        Ok((tx, group))
    }

    /// Makes a group without members. If a rule in the settings of the server names it, it is filled at the next
    /// sign-ins.
    ///
    /// # Errors
    ///
    /// `forbidden` below admin, `conflict` if a group has this name, whatever its case, or if there
    /// are 200 groups already. Otherwise fails if a query fails.
    pub async fn create_group(&self, scope: &Scope, name: &GroupName) -> Result<Group, DbError> {
        retry(|| self.create_group_once(scope, name)).await
    }

    async fn create_group_once(&self, scope: &Scope, name: &GroupName) -> Result<Group, DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.require(WorkspaceRole::Admin)?;
        let groups: i64 = sqlx::query_scalar("SELECT count(*) FROM groups WHERE workspace_id = $1")
            .bind(scope.workspace_id().0)
            .fetch_one(tx.conn())
            .await?;
        if groups >= MOST_GROUPS {
            return Err(TOO_MANY.into());
        }
        let group = GroupId::generate();
        sqlx::query("INSERT INTO groups (workspace_id, id, name) VALUES ($1, $2, $3)")
            .bind(scope.workspace_id().0)
            .bind(group.0)
            .bind(name.as_str())
            .execute(tx.conn())
            .await?;
        tx.tell_made(Made::Group { group_id: group });
        tx.tell_name(Named::NewGroup).await?;
        let made = self::group(tx.conn(), scope.workspace_id(), group).await?;
        commit_people(tx, None, &WorkspaceAudit::GroupCreated { group, name }).await?;
        Ok(made)
    }

    /// Renames a group.
    ///
    /// # Errors
    ///
    /// `forbidden` below admin, `not_found` for an unknown group, `conflict` if another group has
    /// this name, whatever its case, or if the sign-in provider fills this one. Otherwise fails if a query
    /// fails.
    pub async fn rename_group(
        &self,
        scope: &Scope,
        id: GroupId,
        name: &GroupName,
    ) -> Result<Group, DbError> {
        retry(|| self.rename_group_once(scope, id, name)).await
    }

    async fn rename_group_once(
        &self,
        scope: &Scope,
        id: GroupId,
        name: &GroupName,
    ) -> Result<Group, DbError> {
        let (mut tx, group) = self.write_in_group(scope, id).await?;
        require_by_people(&group)?;
        if group.name == *name {
            return Ok(group);
        }
        tx.tell_group_name(id).await?;
        sqlx::query("UPDATE groups SET name = $3 WHERE workspace_id = $1 AND id = $2")
            .bind(scope.workspace_id().0)
            .bind(id.0)
            .bind(name.as_str())
            .execute(tx.conn())
            .await?;
        let entry = WorkspaceAudit::GroupRenamed {
            group: id,
            to: name,
        };
        let renamed = self::group(tx.conn(), scope.workspace_id(), id).await?;
        commit_people(tx, None, &entry).await?;
        Ok(renamed)
    }

    /// Deletes a group, and with it the access it gave.
    ///
    /// # Errors
    ///
    /// `forbidden` below admin, `not_found` for an unknown group, `conflict` if the sign-in provider fills it.
    /// Otherwise fails if a query fails.
    pub async fn delete_group(&self, scope: &Scope, id: GroupId) -> Result<(), DbError> {
        retry(|| self.delete_group_once(scope, id)).await
    }

    async fn delete_group_once(&self, scope: &Scope, id: GroupId) -> Result<(), DbError> {
        let (mut tx, group) = self.write_in_group(scope, id).await?;
        require_by_people(&group)?;
        let members = readers_of(&mut tx, Grantee::Group { group_id: id }).await?;
        let before = held(&mut tx).await?;
        tx.tell_group_gone(id).await?;
        sqlx::query("DELETE FROM groups WHERE workspace_id = $1 AND id = $2")
            .bind(scope.workspace_id().0)
            .bind(id.0)
            .execute(tx.conn())
            .await?;
        stamp(&mut tx, before, None).await?;
        let entry = WorkspaceAudit::GroupDeleted {
            group: id,
            name: &group.name,
        };
        commit_people(tx, Some(members), &entry).await
    }

    /// Puts a member of the workspace in a group. Does nothing if they are in it.
    ///
    /// # Errors
    ///
    /// `forbidden` below admin, `not_found` for an unknown group and for someone who is no member of
    /// the workspace, `conflict` if the sign-in provider fills the group. Otherwise fails if a query fails.
    pub async fn add_group_member(
        &self,
        scope: &Scope,
        id: GroupId,
        user: UserId,
    ) -> Result<(), DbError> {
        retry(|| self.add_group_member_once(scope, id, user)).await
    }

    async fn add_group_member_once(
        &self,
        scope: &Scope,
        id: GroupId,
        user: UserId,
    ) -> Result<(), DbError> {
        let (mut tx, group) = self.write_in_group(scope, id).await?;
        require_by_people(&group)?;
        let person = tx.look_at_person(user).await?;
        if !put_in_group(&mut tx, id, user, None).await? {
            return Ok(());
        }
        tx.tell_group(person, user, id, Turn::In).await?;
        let entry = WorkspaceAudit::GroupMemberAdded {
            user,
            group: &group.name,
        };
        commit_people(tx, Some(Readers::People(vec![user])), &entry).await
    }

    /// Takes someone out of a group, also of one that the sign-in provider fills. Does nothing if they are not
    /// in it.
    ///
    /// # Errors
    ///
    /// `forbidden` below admin, `not_found` for an unknown group and for someone who is no member of the
    /// workspace. Otherwise fails if a query fails.
    pub async fn remove_group_member(
        &self,
        scope: &Scope,
        id: GroupId,
        user: UserId,
    ) -> Result<AfterGroup, DbError> {
        retry(|| self.remove_group_member_once(scope, id, user)).await
    }

    async fn remove_group_member_once(
        &self,
        scope: &Scope,
        id: GroupId,
        user: UserId,
    ) -> Result<AfterGroup, DbError> {
        let (mut tx, group) = self.write_in_group(scope, id).await?;
        let after = after(&group);
        let person = tx.look_at_person(user).await?;
        if !take_from_group(&mut tx, id, user).await? {
            // The same as for putting them in: nothing is said about somebody who is not in the workspace.
            tx.role_of(user).await?.ok_or(NO_MEMBER)?;
            return Ok(after);
        }
        tx.tell_group(person, user, id, Turn::Out).await?;
        let entry = WorkspaceAudit::GroupMemberRemoved {
            user,
            group: &group.name,
        };
        commit_people(tx, Some(Readers::People(vec![user])), &entry).await?;
        Ok(after)
    }
}
