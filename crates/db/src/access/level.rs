//! What a person may do with the pages of each access list.

use std::collections::HashMap;

use sqlx::Postgres;
use sqlx::postgres::{PgArguments, PgRow};
use sqlx::query::QueryAs;
use uuid::Uuid;
use zettel_api::{AccessLevel, AccessListId, UserId, WorkspaceId};

use crate::codec::decode;
use crate::{Db, DbError, Scope};

/// The start of every statement that depends on what somebody can read: `WITH … readable AS (…)`,
/// which has a row `(id, level)` for each access list they can read, and none for the others. Join
/// it with `r.id = p.access_list_id`. Go on with a `SELECT`, or with a comma and another `WITH` query.
///
/// `$1` is the workspace, `$2` the person and `$3` the highest level that counts; [`as_reader`] binds
/// them, so a statement's own values start at `$4`.
///
/// - Someone has the highest level granted to them, to a group they are in, or to everyone, on the
///   list or on one that it inherits from.
/// - Everyone does not include guests, and a guest never has more than `edit` (30).
/// - Role and groups are read here and not taken from a `Scope`, which may be older. Someone who is
///   not a member has nothing, whatever the grants say.
macro_rules! readable_cte {
    () => {
        "WITH RECURSIVE me AS (
           SELECT m.role FROM memberships m WHERE m.workspace_id = $1 AND m.user_id = $2
         ), granted AS (
           SELECT g.access_list_id AS id, g.level FROM access_grants g
            WHERE g.workspace_id = $1 AND g.user_id = $2
           UNION ALL
           SELECT g.access_list_id, g.level
             FROM group_members gm
             JOIN access_grants g ON g.workspace_id = $1 AND g.group_id = gm.group_id
            WHERE gm.workspace_id = $1 AND gm.user_id = $2
           UNION ALL
           SELECT g.access_list_id, g.level FROM access_grants g
            WHERE g.workspace_id = $1 AND g.user_id IS NULL AND g.group_id IS NULL
              AND EXISTS (SELECT 1 FROM me WHERE me.role <> 'guest')
         ), mine AS (
           SELECT id, level FROM granted
           UNION
           SELECT l.id, mine.level FROM mine
             JOIN access_lists l ON l.workspace_id = $1 AND l.inherits_from = mine.id
         ), readable AS (
           SELECT mine.id, LEAST(max(mine.level), $3::smallint,
                    CASE WHEN me.role = 'guest' THEN 30 ELSE 40 END)::smallint AS level
             FROM mine CROSS JOIN me GROUP BY mine.id, me.role
         ) "
    };
}
pub(crate) use readable_cte;

/// A statement that begins with [`readable_cte`], for what a member sees now.
pub(crate) fn as_reader<T>(
    sql: &'static str,
    scope: &Scope,
) -> QueryAs<'static, Postgres, T, PgArguments>
where
    T: for<'r> sqlx::FromRow<'r, PgRow>,
{
    as_person(sql, scope.workspace_id(), scope.user_id(), scope.ceiling())
}

/// The same for somebody who does not call: whoever made an invite, for example.
pub(crate) fn as_person<T>(
    sql: &'static str,
    workspace: WorkspaceId,
    person: UserId,
    ceiling: AccessLevel,
) -> QueryAs<'static, Postgres, T, PgArguments>
where
    T: for<'r> sqlx::FromRow<'r, PgRow>,
{
    sqlx::query_as(sql)
        .bind(workspace.0)
        .bind(person.0)
        .bind(ceiling.as_i16())
}

/// The access lists that one member can read, with their level on each, at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadableLists(HashMap<AccessListId, AccessLevel>);

impl ReadableLists {
    /// What the member may do with the pages of `list`; `None` if they cannot see them.
    #[must_use]
    pub fn level(&self, list: AccessListId) -> Option<AccessLevel> {
        self.0.get(&list).copied()
    }
}

impl Db {
    /// Every list the caller can read. Empty for someone who has left since they entered.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn readable_lists(&self, scope: &Scope) -> Result<ReadableLists, DbError> {
        let rows: Vec<(Uuid, i16)> = as_reader(
            concat!(readable_cte!(), "SELECT id, level FROM readable"),
            scope,
        )
        .fetch_all(&self.pool)
        .await?;
        let lists = rows
            .into_iter()
            .map(|(list, level)| Ok((AccessListId(list), decode(level)?)));
        lists.collect::<Result<_, DbError>>().map(ReadableLists)
    }
}
