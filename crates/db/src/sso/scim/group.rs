//! The groups on the list, and who is in them.

use std::collections::{BTreeMap, BTreeSet};

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::ApiErrorCode;

use super::hold::may_lose;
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

/// The names of the groups that people are in, by the id that they have on the list.
pub(super) type Names = BTreeMap<Uuid, BTreeSet<String>>;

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
            alter(tx.conn(), &caller.issuer, id, change).await?;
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
    ) -> Result<ScimGroup, DbError> {
        retry(|| async {
            let mut tx = self.write_list(caller).await?;
            group(tx.conn(), caller, id).await?;
            alter(tx.conn(), &caller.issuer, id, change).await?;
            let group = group(tx.conn(), caller, id).await?;
            tx.commit().await?;
            Ok(group)
        })
        .await
    }

    /// # Errors
    ///
    /// As for [`Db::change_scim_group`].
    pub async fn delete_scim_group(&self, caller: &ScimCaller, id: Uuid) -> Result<(), DbError> {
        retry(|| async {
            let mut tx = self.write_list(caller).await?;
            let members = group(tx.conn(), caller, id).await?.members;
            let before = names_of(tx.conn(), &members).await?;
            sqlx::query("DELETE FROM scim_groups WHERE id = $1")
                .bind(id)
                .execute(tx.conn())
                .await?;
            moved(tx.conn(), &caller.issuer, &members, &before).await?;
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

async fn members(conn: &mut PgConnection, group: Uuid) -> Result<Vec<Uuid>, DbError> {
    Ok(
        sqlx::query_scalar("SELECT person_id FROM scim_members WHERE group_id = $1")
            .bind(group)
            .fetch_all(conn)
            .await?,
    )
}

/// Makes the change, and writes down what it means for everybody who was in the group or is in it now.
async fn alter(
    conn: &mut PgConnection,
    issuer: &str,
    id: Uuid,
    change: &ScimGroupChange,
) -> Result<(), DbError> {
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
    let mut people: BTreeSet<Uuid> = members(&mut *conn, id).await?.into_iter().collect();
    for step in &change.members {
        let (ScimMembers::Add(some) | ScimMembers::Remove(some) | ScimMembers::Are(some)) = step;
        people.extend(some);
    }
    let people: Vec<Uuid> = people.into_iter().collect();
    let before = names_of(&mut *conn, &people).await?;
    sqlx::query(
        "UPDATE scim_groups SET name = coalesce($2, name), external_id = coalesce($3, external_id) WHERE id = $1",
    )
    .bind(id)
    .bind(change.name.as_deref())
    .bind(change.external_id.as_deref())
    .execute(&mut *conn)
    .await?;
    for step in &change.members {
        let (gone, new): (&str, &[Uuid]) = match step {
            ScimMembers::Add(new) => ("none", new),
            ScimMembers::Remove(gone) => ("these", gone),
            ScimMembers::Are(all) => ("others", all),
        };
        sqlx::query(
            "DELETE FROM scim_members
              WHERE group_id = $1 AND CASE $2 WHEN 'these' THEN person_id = ANY($3)
                                              WHEN 'others' THEN person_id <> ALL($3) ELSE FALSE END",
        )
        .bind(id)
        .bind(gone)
        .bind(new)
        .execute(&mut *conn)
        .await?;
        if !matches!(step, ScimMembers::Remove(_)) {
            sqlx::query(
                "INSERT INTO scim_members (group_id, person_id)
                 SELECT $1, p.id FROM scim_people p WHERE p.issuer = $2 AND p.is_listed AND p.id = ANY($3)
                 ON CONFLICT DO NOTHING",
            )
            .bind(id)
            .bind(issuer)
            .bind(new)
            .execute(&mut *conn)
            .await?;
        }
    }
    moved(conn, issuer, &people, &before).await
}

/// The groups that these people are in, by name: the provider and the rules know a group by that.
pub(super) async fn names_of(conn: &mut PgConnection, people: &[Uuid]) -> Result<Names, DbError> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT m.person_id, g.name FROM scim_members m JOIN scim_groups g ON g.id = m.group_id
          WHERE m.person_id = ANY($1)",
    )
    .bind(people)
    .fetch_all(conn)
    .await?;
    let mut names = Names::new();
    for (person, name) in rows {
        names.entry(person).or_default().insert(name);
    }
    Ok(names)
}

/// These people were in the groups `before`, and may be in others now. What the provider named last for each of them
/// changes by exactly that: a group that has not come yet is no group that they have left. The rules are looked at for
/// them, and whoever can be asked about is asked about.
///
/// Nothing is written down for somebody whose groups the provider has never named: then nobody knows which of them are
/// missing here.
pub(super) async fn moved(
    conn: &mut PgConnection,
    issuer: &str,
    people: &[Uuid],
    before: &Names,
) -> Result<(), DbError> {
    lock_accounts(&mut *conn, issuer, people).await?;
    let after = names_of(&mut *conn, people).await?;
    let none = BTreeSet::new();
    let mut all_left = Vec::new();
    for &person in people {
        let was = before.get(&person).unwrap_or(&none);
        let is = after.get(&person).unwrap_or(&none);
        let left: Vec<String> = was.difference(is).cloned().collect();
        let joined: Vec<String> = is.difference(was).cloned().collect();
        if !joined.is_empty() {
            joins(&mut *conn, issuer, person, &joined).await?;
        }
        if !left.is_empty() {
            all_left.push((person, left));
        }
    }
    if all_left.is_empty() {
        return Ok(());
    }
    let who: Vec<Uuid> = all_left.iter().map(|(person, _)| *person).collect();
    let may = may_lose(&mut *conn, issuer, &who).await?;
    for (person, left) in all_left {
        if may.contains(&person) {
            leaves(&mut *conn, issuer, person, &left).await?;
            continue;
        }
        sqlx::query(
            "UPDATE scim_people SET held_groups = ARRAY(SELECT DISTINCT unnest(held_groups || $2) ORDER BY 1)
              WHERE id = $1",
        )
        .bind(person)
        .bind(&left)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Locks the accounts that are connected to these people. Whoever signs one of them in, or stores what the provider has
/// answered about them, does so too before it writes to their connection.
async fn lock_accounts(
    conn: &mut PgConnection,
    issuer: &str,
    people: &[Uuid],
) -> Result<(), DbError> {
    sqlx::query(
        "SELECT 1 FROM users u
          WHERE u.id IN (SELECT i.user_id FROM identities i JOIN scim_people p ON p.issuer = i.issuer AND p.subject = i.subject
                          WHERE p.issuer = $1 AND p.id = ANY($2))
          ORDER BY u.id FOR NO KEY UPDATE",
    )
    .bind(issuer)
    .bind(people)
    .execute(conn)
    .await?;
    Ok(())
}

async fn joins(
    conn: &mut PgConnection,
    issuer: &str,
    person: Uuid,
    names: &[String],
) -> Result<(), DbError> {
    // Whoever is held for these groups has them again, and maybe for nothing else.
    sqlx::query(
        "UPDATE scim_people p
            SET held_groups = l.rest, held_since = CASE WHEN p.is_active AND l.rest = '{}' THEN NULL ELSE p.held_since END
           FROM (SELECT ARRAY(SELECT held FROM scim_people h, unnest(h.held_groups) AS held
                               WHERE h.id = $1 AND held <> ALL($2) ORDER BY 1) AS rest) l
          WHERE p.id = $1 AND p.held_since IS NOT NULL",
    )
    .bind(person)
    .bind(names)
    .execute(&mut *conn)
    .await?;
    name_groups(conn, issuer, person, (&[], names)).await
}

/// These are no groups of theirs any more, for the rules.
pub(super) async fn leaves(
    conn: &mut PgConnection,
    issuer: &str,
    person: Uuid,
    names: &[String],
) -> Result<(), DbError> {
    if names.is_empty() {
        return Ok(());
    }
    name_groups(conn, issuer, person, (names, &[])).await
}

async fn name_groups(
    conn: &mut PgConnection,
    issuer: &str,
    person: Uuid,
    (left, joined): (&[String], &[String]),
) -> Result<(), DbError> {
    sqlx::query(
        "UPDATE identities i
            SET provider_groups = ARRAY(SELECT DISTINCT name FROM unnest(i.provider_groups || $4) AS name
                                         WHERE name <> ALL($3) ORDER BY 1),
                follow_due_at = clock_timestamp(), groups_said_at = clock_timestamp()
           FROM scim_people p
          WHERE p.id = $2 AND i.issuer = $1 AND i.subject = p.subject AND i.provider_groups IS NOT NULL",
    )
    .bind(issuer)
    .bind(person)
    .bind(left)
    .bind(joined)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "UPDATE sso_refresh_tokens t SET called_at = now(), next_at = least(t.next_at, now())
           FROM scim_people p
          WHERE p.id = $2 AND t.issuer = $1 AND t.subject = p.subject AND t.refused_at IS NULL",
    )
    .bind(issuer)
    .bind(person)
    .execute(conn)
    .await?;
    Ok(())
}
