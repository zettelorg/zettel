//! What rules have given, as it is stored.

use std::collections::BTreeMap;

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{GroupEffect, GroupFill, GroupId, UserId, WorkspaceId, WorkspaceSlug};

use super::GroupRules;
use super::decide::{Given, Seat, Standing};
use crate::DbError;
use crate::codec::decode;

/// A workspace that a rule names, and how somebody stands in it.
#[derive(Debug)]
pub(super) struct Place {
    pub(super) workspace: WorkspaceId,
    pub(super) standing: Standing,
    /// The groups of the workspace that rules name, by name.
    pub(super) seats: BTreeMap<String, (GroupId, Seat)>,
}

#[derive(sqlx::FromRow)]
struct SeatRow {
    slug: String,
    id: Uuid,
    name: String,
    is_in: bool,
    provider_group: Option<String>,
}

#[derive(sqlx::FromRow)]
struct PlaceRow {
    slug: String,
    id: Uuid,
    role: Option<String>,
    provider_group: Option<String>,
    given_role: Option<String>,
    follows: Option<bool>,
}

impl PlaceRow {
    fn given(&self) -> Result<Option<Given>, DbError> {
        let given = self.provider_group.clone().zip(self.given_role.as_deref());
        let given = given.zip(self.follows).map(|((group, role), follows)| {
            Ok(Given {
                group,
                role: decode(role)?,
                effect: if follows {
                    GroupEffect::Follow
                } else {
                    GroupEffect::Add
                },
            })
        });
        given.transpose()
    }
}

impl Place {
    /// In a workspace that is about to be made.
    pub(super) fn nowhere() -> Self {
        Self {
            workspace: WorkspaceId(Uuid::nil()),
            standing: Standing::Stranger,
            seats: BTreeMap::new(),
        }
    }
}

/// The workspaces of `slugs`, by address, with the groups that rules name. One that does not exist, or was deleted,
/// is not among them.
pub(super) async fn places(
    conn: &mut PgConnection,
    user: UserId,
    slugs: &[&WorkspaceSlug],
    rules: GroupRules<'_>,
) -> Result<BTreeMap<String, Place>, DbError> {
    let slugs: Vec<&str> = slugs.iter().map(|slug| slug.as_str()).collect();
    let mut places = standings(&mut *conn, user, &slugs).await?;
    if rules.groups.is_empty() {
        return Ok(places);
    }
    let names: Vec<&str> = rules
        .groups
        .iter()
        .map(|rule| rule.fills.as_str())
        .collect();
    let rows: Vec<SeatRow> = sqlx::query_as(
        "SELECT w.slug, g.id, g.name, gm.user_id IS NOT NULL AS is_in, gm.provider_group
           FROM workspaces w
           JOIN groups g ON g.workspace_id = w.id AND g.name = ANY($3)
           LEFT JOIN group_members gm
             ON gm.workspace_id = w.id AND gm.group_id = g.id AND gm.user_id = $1
          WHERE w.slug = ANY($2) AND w.deleted_at IS NULL",
    )
    .bind(user.0)
    .bind(slugs)
    .bind(names)
    .fetch_all(conn)
    .await?;
    for row in rows {
        let seat = match row.provider_group {
            _ if !row.is_in => Seat::Free,
            None => Seat::ByHand,
            Some(group) => Seat::ByRule(group),
        };
        if let Some(place) = places.get_mut(&row.slug) {
            place.seats.insert(row.name, (GroupId(row.id), seat));
        }
    }
    Ok(places)
}

async fn standings(
    conn: &mut PgConnection,
    user: UserId,
    slugs: &[&str],
) -> Result<BTreeMap<String, Place>, DbError> {
    let rows: Vec<PlaceRow> = sqlx::query_as(
        "SELECT w.slug, w.id, m.role, r.provider_group, r.role AS given_role, r.follows
           FROM workspaces w
           LEFT JOIN memberships m ON m.workspace_id = w.id AND m.user_id = $1
           LEFT JOIN membership_rules r ON r.workspace_id = w.id AND r.user_id = $1
          WHERE w.slug = ANY($2) AND w.deleted_at IS NULL
          ORDER BY r.provider_group COLLATE \"C\"",
    )
    .bind(user.0)
    .bind(slugs)
    .fetch_all(conn)
    .await?;
    let mut places = BTreeMap::new();
    for row in rows {
        let given = row.given()?;
        let role = row.role.as_deref().map(decode).transpose()?;
        let place = places.entry(row.slug).or_insert_with(|| Place {
            workspace: WorkspaceId(row.id),
            standing: match role {
                None => Standing::Stranger,
                Some(_) => Standing::ByHand,
            },
            seats: BTreeMap::new(),
        });
        let Some((role, given)) = role.zip(given) else {
            continue;
        };
        match &mut place.standing {
            Standing::ByRules(_, all) => all.push(given),
            other @ (Standing::Stranger | Standing::ByHand) => {
                *other = Standing::ByRules(role, vec![given]);
            }
        }
    }
    Ok(places)
}

/// Whether the account is connected to somebody at this provider. To be asked with the account locked.
pub(super) async fn is_connected(
    conn: &mut PgConnection,
    user: UserId,
    issuer: &str,
) -> Result<bool, DbError> {
    let found = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM identities WHERE user_id = $1 AND issuer = $2)",
    );
    Ok(found.bind(user.0).bind(issuer).fetch_one(conn).await?)
}

/// Writes down what rules give the member `user` now, in the place of what they gave before.
pub(super) async fn store(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
    user: UserId,
    given: &[Given],
) -> Result<(), DbError> {
    keep_by_hand(conn, workspace, user).await?;
    let groups: Vec<&str> = given.iter().map(|given| given.group.as_str()).collect();
    let roles: Vec<&str> = given.iter().map(|given| given.role.as_str()).collect();
    let follows = given.iter().map(|given| match given.effect {
        GroupEffect::Add => false,
        GroupEffect::Follow => true,
    });
    sqlx::query(
        "INSERT INTO membership_rules (workspace_id, user_id, provider_group, role, follows)
         SELECT $1, $2, * FROM unnest($3::text[], $4::text[], $5::bool[])",
    )
    .bind(workspace.0)
    .bind(user.0)
    .bind(groups)
    .bind(roles)
    .bind(follows.collect::<Vec<_>>())
    .execute(conn)
    .await?;
    Ok(())
}

/// Writes down which groups are filled, for everybody who would change one by hand. At the start of the server.
pub(in crate::sso) async fn store_fills(
    conn: &mut PgConnection,
    rules: &[GroupFill],
) -> Result<(), DbError> {
    sqlx::query("DELETE FROM sso_group_rules")
        .execute(&mut *conn)
        .await?;
    for rule in rules {
        sqlx::query(
            "INSERT INTO sso_group_rules (workspace_slug, group_name, provider_group)
             VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
        )
        .bind(rule.workspace.as_str())
        .bind(rule.fills.as_str())
        .bind(&rule.group)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Forgets that rules let `user` in, so that no rule touches the membership any more. For a role that somebody in
/// the workspace gives them.
pub(crate) async fn keep_by_hand(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
    user: UserId,
) -> Result<(), DbError> {
    sqlx::query("DELETE FROM membership_rules WHERE workspace_id = $1 AND user_id = $2")
        .bind(workspace.0)
        .bind(user.0)
        .execute(conn)
        .await?;
    Ok(())
}
