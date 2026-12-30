//! The groups on the list, and who is in them.

use std::collections::BTreeSet;

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::ApiErrorCode;

use super::gave::{also_known_as, join_group, leave_group};
use super::person::NOBODY;
use super::{ScimCaller, ScimGroup, ScimGroupChange, ScimMembers, ScimPage, ScimWanted};
use crate::write::retry;
use crate::{Db, DbError, Refusal};

const NO_NAME: Refusal = Refusal::new(
    ApiErrorCode::BadRequest,
    "a group needs a displayName: that is what the rules call it",
);

const ANOTHER_GROUP: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "another group on the list has this externalId",
);

#[derive(sqlx::FromRow)]
struct GroupRow {
    id: Uuid,
    external_id: Option<String>,
    name: String,
    members: Vec<Uuid>,
}

impl From<GroupRow> for ScimGroup {
    fn from(row: GroupRow) -> Self {
        Self {
            id: row.id,
            external_id: row.external_id,
            name: row.name,
            members: row.members,
        }
    }
}

/// Every group on the list of `$1`: with the id `$2`, the provider's id `$3` or the name `$4`, if one of them is there.
macro_rules! listed {
    () => {
        " FROM scim_groups g WHERE g.issuer = $1 AND ($2::uuid IS NULL OR g.id = $2)
             AND ($3::text IS NULL OR g.external_id = $3) AND ($4::text IS NULL OR lower(g.name) = lower($4))"
    };
}

impl Db {
    /// Puts a group on the list. One with the same id at the provider is that one, and changes.
    ///
    /// # Errors
    ///
    /// `bad_request` without a name. `unauthenticated` if the secret of `caller` is good no more. Otherwise fails if a
    /// query fails.
    pub async fn add_scim_group(
        &self,
        caller: &ScimCaller,
        change: &ScimGroupChange,
    ) -> Result<ScimGroup, DbError> {
        retry(|| async {
            let name = change.name.as_deref().ok_or(NO_NAME)?;
            let mut tx = self.write_list(caller).await?;
            let there: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM scim_groups WHERE issuer = $1 AND external_id = $2",
            )
            .bind(&caller.issuer)
            .bind(change.external_id.as_deref())
            .fetch_optional(tx.conn())
            .await?;
            let id = if let Some(id) = there {
                id
            } else {
                let id = Uuid::now_v7();
                sqlx::query("INSERT INTO scim_groups (id, issuer, external_id, name) VALUES ($1, $2, $3, $4)")
                    .bind(id)
                    .bind(&caller.issuer)
                    .bind(change.external_id.as_deref())
                    .bind(name)
                    .execute(tx.conn())
                    .await?;
                id
            };
            alter(tx.conn(), caller, id, change).await?;
            let group = group(tx.conn(), caller, id).await?;
            tx.commit().await?;
            Ok(group)
        })
        .await
    }

    /// Gives a group another name, or other members, in the order of `change`.
    ///
    /// # Errors
    ///
    /// `not_found` if there is none with this id. Otherwise as [`Db::add_scim_group`].
    pub async fn change_scim_group(
        &self,
        caller: &ScimCaller,
        id: Uuid,
        change: &ScimGroupChange,
    ) -> Result<(), DbError> {
        retry(|| async {
            let mut tx = self.write_list(caller).await?;
            alter(tx.conn(), caller, id, change).await?;
            tx.commit().await
        })
        .await
    }

    /// # Errors
    ///
    /// As for [`Db::change_scim_group`].
    pub async fn delete_scim_group(&self, caller: &ScimCaller, id: Uuid) -> Result<(), DbError> {
        retry(|| async {
            let mut tx = self.write_list(caller).await?;
            let name = name(tx.conn(), caller, id).await?;
            let mut left = members(tx.conn(), id).await?;
            left.extend(also_known_as(tx.conn(), &caller.issuer, &name).await?);
            sqlx::query("DELETE FROM scim_groups WHERE id = $1")
                .bind(id)
                .execute(tx.conn())
                .await?;
            gone_from(tx.conn(), &caller.issuer, &name, left).await?;
            tx.commit().await
        })
        .await
    }

    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn scim_groups(
        &self,
        caller: &ScimCaller,
        wanted: &ScimWanted,
        (after, most): (u32, u32),
    ) -> Result<ScimPage<ScimGroup>, DbError> {
        let (id, external, named) = match wanted {
            ScimWanted::All => (None, None, None),
            ScimWanted::Id(id) => (Some(*id), None, None),
            ScimWanted::External(id) => (None, Some(id.as_str()), None),
            ScimWanted::Named(name) => (None, None, Some(name.as_str())),
        };
        if let Some(id) = id {
            // Whoever reads one compares its members with their own.
            sqlx::query("UPDATE scim_groups SET checked_at = now() WHERE issuer = $1 AND id = $2")
                .bind(&caller.issuer)
                .bind(id)
                .execute(&self.pool)
                .await?;
        }
        let mut conn = self.pool.acquire().await?;
        let total: i64 = sqlx::query_scalar(concat!("SELECT count(*)", listed!()))
            .bind(&caller.issuer)
            .bind(id)
            .bind(external)
            .bind(named)
            .fetch_one(&mut *conn)
            .await?;
        let rows: Vec<GroupRow> = sqlx::query_as(concat!(
            "SELECT g.id, g.external_id, g.name,
                    ARRAY(SELECT m.person_id FROM scim_members m WHERE m.group_id = g.id ORDER BY 1) AS members",
            listed!(),
            " ORDER BY g.id OFFSET $5 LIMIT $6"
        ))
        .bind(&caller.issuer)
        .bind(id)
        .bind(external)
        .bind(named)
        .bind(i64::from(after))
        .bind(i64::from(most))
        .fetch_all(&mut *conn)
        .await?;
        Ok(ScimPage {
            total: total.unsigned_abs(),
            items: rows.into_iter().map(ScimGroup::from).collect(),
        })
    }
}

async fn group(
    conn: &mut PgConnection,
    caller: &ScimCaller,
    id: Uuid,
) -> Result<ScimGroup, DbError> {
    let row: Option<GroupRow> = sqlx::query_as(
        "SELECT g.id, g.external_id, g.name,
                ARRAY(SELECT m.person_id FROM scim_members m WHERE m.group_id = g.id ORDER BY 1) AS members
           FROM scim_groups g WHERE g.issuer = $1 AND g.id = $2",
    )
    .bind(&caller.issuer)
    .bind(id)
    .fetch_optional(conn)
    .await?;
    Ok(row.ok_or(NOBODY)?.into())
}

/// What the provider calls the group, which the caller holds with the list.
async fn name(conn: &mut PgConnection, caller: &ScimCaller, id: Uuid) -> Result<String, DbError> {
    let name: Option<String> =
        sqlx::query_scalar("SELECT name FROM scim_groups WHERE issuer = $1 AND id = $2")
            .bind(&caller.issuer)
            .bind(id)
            .fetch_optional(conn)
            .await?;
    Ok(name.ok_or(NOBODY)?)
}

async fn members(conn: &mut PgConnection, group: Uuid) -> Result<Vec<Uuid>, DbError> {
    Ok(
        sqlx::query_scalar("SELECT person_id FROM scim_members WHERE group_id = $1")
            .bind(group)
            .fetch_all(conn)
            .await?,
    )
}

/// Makes the change, and writes down what it means. Only those are looked at for whom something is different: a group can
/// have thousands of members, and one comes or goes.
async fn alter(
    conn: &mut PgConnection,
    caller: &ScimCaller,
    id: Uuid,
    change: &ScimGroupChange,
) -> Result<(), DbError> {
    let issuer = &caller.issuer;
    let was = name(&mut *conn, caller, id).await?;
    if let Some(external) = &change.external_id {
        let is_taken: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM scim_groups WHERE issuer = $1 AND external_id = $2 AND id <> $3)",
        )
        .bind(issuer)
        .bind(external)
        .bind(id)
        .fetch_one(&mut *conn)
        .await?;
        if is_taken {
            return Err(ANOTHER_GROUP.into());
        }
    }
    let called: String = sqlx::query_scalar(
        "UPDATE scim_groups SET name = coalesce($2, name), external_id = coalesce($3, external_id), checked_at = now()
          WHERE id = $1 RETURNING name",
    )
    .bind(id)
    .bind(change.name.as_deref())
    .bind(change.external_id.as_deref())
    .fetch_one(&mut *conn)
    .await?;
    if was != called {
        // A group is its name for the rules, so everybody leaves one and joins another.
        let mut all = members(&mut *conn, id).await?;
        join_group(&mut *conn, issuer, &called, &all).await?;
        all.extend(also_known_as(&mut *conn, issuer, &was).await?);
        gone_from(&mut *conn, issuer, &was, all).await?;
    }
    let (mut left, mut joined) = (BTreeSet::new(), BTreeSet::new());
    for step in &change.members {
        let (gone, new) = step_in(&mut *conn, issuer, id, step).await?;
        for person in gone {
            joined.remove(&person);
            left.insert(person);
        }
        for person in new {
            left.remove(&person);
            joined.insert(person);
        }
    }
    let joined: Vec<Uuid> = joined.into_iter().collect();
    join_group(&mut *conn, issuer, &called, &joined).await?;
    gone_from(conn, issuer, &called, left.into_iter().collect()).await
}

/// Who has left with this, and who has come. Somebody who is sent once more counts as having come: the provider has said it.
async fn step_in(
    conn: &mut PgConnection,
    issuer: &str,
    group: Uuid,
    step: &ScimMembers,
) -> Result<(Vec<Uuid>, Vec<Uuid>), DbError> {
    let (gone, new): (&str, &[Uuid]) = match step {
        ScimMembers::Add(new) => ("none", new),
        ScimMembers::Remove(gone) => ("these", gone),
        ScimMembers::Are(all) => ("others", all),
    };
    let left = sqlx::query_scalar(
        "DELETE FROM scim_members m
          WHERE group_id = $1 AND CASE $2 WHEN 'these' THEN person_id = ANY($3)
                                          WHEN 'others' THEN NOT EXISTS (SELECT 1 FROM unnest($3::uuid[]) AS s(id)
                                                                          WHERE s.id = m.person_id)
                                          ELSE FALSE END
         RETURNING person_id",
    )
    .bind(group)
    .bind(gone)
    .bind(new)
    .fetch_all(&mut *conn)
    .await?;
    if matches!(step, ScimMembers::Remove(_)) {
        return Ok((left, Vec::new()));
    }
    let joined = sqlx::query_scalar(
        "WITH known AS (SELECT p.id FROM scim_people p WHERE p.issuer = $2 AND p.is_listed AND p.id = ANY($3)),
              added AS (INSERT INTO scim_members (group_id, person_id) SELECT $1, id FROM known ON CONFLICT DO NOTHING)
         SELECT id FROM known",
    )
    .bind(group)
    .bind(issuer)
    .bind(new)
    .fetch_all(conn)
    .await?;
    Ok((left, joined))
}

/// These people are not in a group with this name any more, but for those who are in another one that is called the same:
/// the provider and the rules know a group by its name.
async fn gone_from(
    conn: &mut PgConnection,
    issuer: &str,
    name: &str,
    people: Vec<Uuid>,
) -> Result<(), DbError> {
    if people.is_empty() {
        return Ok(());
    }
    let left: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT s.id FROM unnest($3::uuid[]) AS s(id)
          WHERE NOT EXISTS (SELECT 1 FROM scim_members m JOIN scim_groups g ON g.id = m.group_id
                             WHERE m.person_id = s.id AND g.issuer = $1 AND g.name = $2)
          ORDER BY s.id",
    )
    .bind(issuer)
    .bind(name)
    .bind(people)
    .fetch_all(&mut *conn)
    .await?;
    leave_group(conn, issuer, name, &left).await
}
