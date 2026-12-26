//! Groups of members.

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{
    ApiErrorCode, Grantee, Group, GroupId, GroupName, UserId, WorkspaceId, WorkspaceRole,
};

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

/// Groups of the workspace `$1`, with their members.
macro_rules! groups {
    ($rest:literal) => {
        concat!(
            "SELECT g.id, g.name, ARRAY(
                 SELECT m.user_id FROM group_members m
                  WHERE m.workspace_id = g.workspace_id AND m.group_id = g.id
                  ORDER BY m.user_id) AS member_ids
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
}

impl TryFrom<GroupRow> for Group {
    type Error = DbError;

    fn try_from(row: GroupRow) -> Result<Self, DbError> {
        Ok(Self {
            id: GroupId(row.id),
            name: decode(row.name)?,
            member_ids: row.member_ids.into_iter().map(UserId).collect(),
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

    /// Makes a group without members.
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
        tx.tell_made(group.0);
        tx.tell_name(Named::NewGroup).await?;
        commit_people(tx, None, &WorkspaceAudit::GroupCreated { group, name }).await?;
        Ok(Group {
            id: group,
            name: name.clone(),
            member_ids: Vec::new(),
        })
    }

    /// Renames a group.
    ///
    /// # Errors
    ///
    /// `forbidden` below admin, `not_found` for an unknown group, `conflict` if another group has
    /// this name, whatever its case. Otherwise fails if a query fails.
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
        if group.name == *name {
            return Ok(group);
        }
        sqlx::query("UPDATE groups SET name = $3 WHERE workspace_id = $1 AND id = $2")
            .bind(scope.workspace_id().0)
            .bind(id.0)
            .bind(name.as_str())
            .execute(tx.conn())
            .await?;
        tx.tell_name(Named::Group(group.name.clone())).await?;
        let entry = WorkspaceAudit::GroupRenamed {
            group: id,
            to: name,
        };
        commit_people(tx, None, &entry).await?;
        Ok(Group {
            name: name.clone(),
            ..group
        })
    }

    /// Deletes a group, and with it the access it gave.
    ///
    /// # Errors
    ///
    /// `forbidden` below admin, `not_found` for an unknown group. Otherwise fails if a query fails.
    pub async fn delete_group(&self, scope: &Scope, id: GroupId) -> Result<(), DbError> {
        retry(|| self.delete_group_once(scope, id)).await
    }

    async fn delete_group_once(&self, scope: &Scope, id: GroupId) -> Result<(), DbError> {
        let (mut tx, group) = self.write_in_group(scope, id).await?;
        let members = readers_of(&mut tx, Grantee::Group { group_id: id }).await?;
        let before = held(&mut tx).await?;
        tx.tell_group_gone(id, &group.name).await?;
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
    /// the workspace. Otherwise fails if a query fails.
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
        let person = tx.look_at_person(user).await?;
        let added = sqlx::query(
            "INSERT INTO group_members (workspace_id, group_id, user_id) VALUES ($1, $2, $3)
             ON CONFLICT (workspace_id, group_id, user_id) DO NOTHING",
        )
        .bind(scope.workspace_id().0)
        .bind(id.0)
        .bind(user.0)
        .execute(tx.conn())
        .await?;
        if added.rows_affected() == 0 {
            return Ok(());
        }
        tx.tell_group(person, user, (id, &group.name), Turn::In)
            .await?;
        let entry = WorkspaceAudit::GroupMemberAdded {
            user,
            group: &group.name,
        };
        commit_people(tx, Some(Readers::People(vec![user])), &entry).await
    }

    /// Takes someone out of a group. Does nothing if they are not in it.
    ///
    /// # Errors
    ///
    /// `forbidden` below admin, `not_found` for an unknown group. Otherwise fails if a query fails.
    pub async fn remove_group_member(
        &self,
        scope: &Scope,
        id: GroupId,
        user: UserId,
    ) -> Result<(), DbError> {
        retry(|| self.remove_group_member_once(scope, id, user)).await
    }

    async fn remove_group_member_once(
        &self,
        scope: &Scope,
        id: GroupId,
        user: UserId,
    ) -> Result<(), DbError> {
        let (mut tx, group) = self.write_in_group(scope, id).await?;
        let before = held(&mut tx).await?;
        let person = tx.look_at_person(user).await?;
        let removed = sqlx::query(
            "DELETE FROM group_members WHERE workspace_id = $1 AND group_id = $2 AND user_id = $3",
        )
        .bind(scope.workspace_id().0)
        .bind(id.0)
        .bind(user.0)
        .execute(tx.conn())
        .await?;
        if removed.rows_affected() == 0 {
            return Ok(());
        }
        stamp(&mut tx, before, Some(user)).await?;
        tx.tell_group(person, user, (id, &group.name), Turn::Out)
            .await?;
        let entry = WorkspaceAudit::GroupMemberRemoved {
            user,
            group: &group.name,
        };
        commit_people(tx, Some(Readers::People(vec![user])), &entry).await
    }
}
