//! Looks at things as they are at this moment of a transaction.

use anyhow::anyhow;
use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{AccessLevel, AccessListId, Grantee, GroupId, PageId, SpaceId, SpaceName, UserId};

use super::deed::{Opens, People, Place, Readers, Who};
use crate::access::{as_person, as_reader, chain_cte, people_cte, readable_cte};
use crate::codec::decode;
use crate::write::WorkspaceTx;
use crate::{DbError, Refusal};

/// How many titles of a path are named, the nearest ones.
const TITLES: i32 = 5;

fn number(count: i64) -> Result<u32, DbError> {
    u32::try_from(count).map_err(|error| DbError::Internal(error.into()))
}

/// Everybody who can read what this list decides about.
pub(super) async fn people_on(tx: &mut WorkspaceTx, list: AccessListId) -> Result<People, DbError> {
    let people: Vec<(Uuid, bool)> = sqlx::query_as(concat!(
        "WITH RECURSIVE ",
        chain_cte!("$2"),
        ", ",
        people_cte!(),
        " SELECT user_id, is_guest FROM people"
    ))
    .bind(tx.scope().workspace_id().0)
    .bind(list.0)
    .fetch_all(tx.conn())
    .await?;
    Ok(people.into_iter().collect())
}

/// Where a page is now, whether the caller can see it or not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow)]
pub(super) struct Spot {
    space_id: Uuid,
    parent_id: Option<Uuid>,
    access_list_id: Uuid,
}

impl Spot {
    pub(super) fn list(self) -> AccessListId {
        AccessListId(self.access_list_id)
    }

    /// What it is in, leaving out how it is shared.
    pub(super) fn container(self) -> (SpaceId, Option<PageId>) {
        (SpaceId(self.space_id), self.parent_id.map(PageId))
    }
}

pub(super) async fn spot_of(tx: &mut WorkspaceTx, page: PageId) -> Result<Spot, DbError> {
    let spot = sqlx::query_as(
        "SELECT space_id, parent_id, access_list_id FROM pages WHERE workspace_id = $1 AND id = $2",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(page.0)
    .fetch_optional(tx.conn())
    .await?;
    spot.ok_or_else(|| DbError::Internal(anyhow!("a page that is being changed is gone")))
}

#[derive(FromRow)]
struct TitleRow {
    title: String,
    has_parent: bool,
    is_readable: bool,
}

/// A page, or the top of a space, as the caller knows it: like the answers about a page, it does not say that
/// there is something they cannot see.
pub(super) async fn place_of(
    tx: &mut WorkspaceTx,
    (space, page): (SpaceId, Option<PageId>),
) -> Result<Place, DbError> {
    let scope = tx.scope().clone();
    let rows = as_reader::<TitleRow>(
        concat!(
            readable_cte!(),
            ", up AS (
               SELECT p.parent_id, p.title, p.access_list_id, 1 AS distance FROM pages p
                WHERE p.workspace_id = $1 AND p.id = $5
               UNION ALL
               SELECT p.parent_id, p.title, p.access_list_id, up.distance + 1 FROM up
                 JOIN pages p ON p.workspace_id = $1 AND p.id = up.parent_id
                WHERE up.distance < $6
             ) SELECT title, parent_id IS NOT NULL AS has_parent,
                      access_list_id IN (SELECT id FROM readable) AS is_readable
                 FROM up ORDER BY distance"
        ),
        &scope,
    );
    let rows = rows.bind(page.map(|page| page.0)).bind(TITLES);
    let rows = rows.fetch_all(tx.conn()).await?;
    let mut titles = Vec::new();
    let mut is_cut = false;
    for row in rows.into_iter().take_while(|row| row.is_readable) {
        titles.push(decode(row.title)?);
        is_cut = row.has_parent;
    }
    titles.reverse();
    let name = as_reader::<(String,)>(
        concat!(
            readable_cte!(),
            "SELECT s.name FROM spaces s
               JOIN access_lists top ON top.workspace_id = $1 AND top.space_id = s.id
                                    AND top.page_id IS NULL
               JOIN readable r ON r.id = top.id
              WHERE s.workspace_id = $1 AND s.id = $5"
        ),
        &scope,
    );
    let name = name.bind(space.0).fetch_optional(tx.conn()).await?;
    Ok(Place {
        space: name.map(|(name,)| decode(name)).transpose()?,
        is_cut,
        titles,
    })
}

/// Which pages below one go along with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Along {
    /// Those that are in the trash because of `root`, or without one those that are not in the trash.
    All { root: Option<PageId> },
    /// Those that are read by whoever reads it: not one that stands alone, or what is below that.
    Followers,
}

/// How many there are, and how many of them the caller cannot see.
pub(super) async fn below(
    tx: &mut WorkspaceTx,
    page: PageId,
    along: Along,
) -> Result<(u32, u32), DbError> {
    let scope = tx.scope().clone();
    let (root, follows) = match along {
        Along::All { root } => (root, false),
        Along::Followers => (None, true),
    };
    let sql = concat!(
        readable_cte!(),
        ", sub AS (
           SELECT $5::uuid AS id, NULL::uuid AS access_list_id
           UNION ALL
           SELECT c.id, c.access_list_id FROM sub s
             JOIN pages c ON c.workspace_id = $1 AND c.parent_id = s.id
                         AND c.trash_root_id IS NOT DISTINCT FROM $6
            WHERE NOT ($7 AND EXISTS (SELECT 1 FROM access_lists l
                                       WHERE l.workspace_id = $1 AND l.page_id = c.id
                                         AND l.inherits_from IS NULL))
         ) SELECT count(*), count(*) FILTER (WHERE access_list_id NOT IN (SELECT id FROM readable))
             FROM sub WHERE access_list_id IS NOT NULL"
    );
    let (all, hidden): (i64, i64) = as_reader(sql, &scope)
        .bind(page.0)
        .bind(root.map(|root| root.0))
        .bind(follows)
        .fetch_one(tx.conn())
        .await?;
    Ok((number(all)?, number(hidden)?))
}

/// Everybody in the workspace, or those in a group.
pub(super) async fn members(
    tx: &mut WorkspaceTx,
    group: Option<GroupId>,
) -> Result<People, DbError> {
    let people: Vec<(Uuid, bool)> = sqlx::query_as(
        "SELECT m.user_id, m.role = 'guest' FROM memberships m
          WHERE m.workspace_id = $1
            AND ($2::uuid IS NULL OR EXISTS (
                  SELECT 1 FROM group_members gm
                   WHERE gm.workspace_id = $1 AND gm.group_id = $2 AND gm.user_id = m.user_id))",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(group.map(|group| group.0))
    .fetch_all(tx.conn())
    .await?;
    Ok(people.into_iter().collect())
}

pub(super) async fn who(tx: &mut WorkspaceTx, grantee: Grantee) -> Result<Who, DbError> {
    let workspace = tx.scope().workspace_id();
    match grantee {
        Grantee::Everyone => Ok(Who::Everyone),
        Grantee::User { user_id } => {
            let found: Option<(String, String, String)> = sqlx::query_as(
                "SELECT u.display_name, u.email, m.role FROM memberships m
                   JOIN users u ON u.id = m.user_id
                  WHERE m.workspace_id = $1 AND m.user_id = $2",
            )
            .bind(workspace.0)
            .bind(user_id.0)
            .fetch_optional(tx.conn())
            .await?;
            let (name, email, role) = found.ok_or(crate::tenancy::NO_MEMBER)?;
            Ok(Who::Person {
                name: decode(name)?,
                email: decode(email)?,
                role: decode(role.as_str())?,
            })
        }
        Grantee::Group { group_id } => {
            let name: Option<String> =
                sqlx::query_scalar("SELECT name FROM groups WHERE workspace_id = $1 AND id = $2")
                    .bind(workspace.0)
                    .bind(group_id.0)
                    .fetch_optional(tx.conn())
                    .await?;
            let people = members(tx, Some(group_id)).await?;
            Ok(Who::Group {
                name: decode(name.ok_or(crate::tenancy::NO_GROUP)?)?,
                people: Readers::count(people.values()),
            })
        }
    }
}

/// The access lists that somebody can read what they decide about, among those that the caller can.
pub(super) async fn lists_of(tx: &mut WorkspaceTx, user: UserId) -> Result<Vec<Uuid>, DbError> {
    const LISTS: &str = concat!(readable_cte!(), "SELECT id FROM readable");
    let scope = tx.scope().clone();
    let theirs: Vec<(Uuid,)> = as_person(LISTS, scope.workspace_id(), user, AccessLevel::Full)
        .fetch_all(tx.conn())
        .await?;
    let callers: Vec<(Uuid,)> = as_reader(LISTS, &scope).fetch_all(tx.conn()).await?;
    let is_seen = |list: &(Uuid,)| callers.contains(list);
    let seen = theirs.into_iter().filter(is_seen);
    Ok(seen.map(|(list,)| list).collect())
}

/// How many live pages somebody opens more and fewer, after a change to `now` from `before`.
pub(super) async fn opens(
    tx: &mut WorkspaceTx,
    before: &[Uuid],
    now: &[Uuid],
) -> Result<Opens, DbError> {
    let not_in = |these: &[Uuid], those: &[Uuid]| {
        let new = these.iter().filter(|list| !those.contains(list));
        new.copied().collect::<Vec<_>>()
    };
    let (more, fewer): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE access_list_id = ANY($2)),
                count(*) FILTER (WHERE access_list_id = ANY($3))
           FROM pages WHERE workspace_id = $1 AND trashed_at IS NULL",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(not_in(now, before))
    .bind(not_in(before, now))
    .fetch_one(tx.conn())
    .await?;
    Ok(Opens {
        more: number(more)?,
        fewer: number(fewer)?,
    })
}

/// How many access lists a group is on, among those that the caller can read.
pub(super) async fn lists_with(tx: &mut WorkspaceTx, group: GroupId) -> Result<u32, DbError> {
    let scope = tx.scope().clone();
    let sql = concat!(
        readable_cte!(),
        "SELECT count(*) FROM access_grants g JOIN readable r ON r.id = g.access_list_id
          WHERE g.workspace_id = $1 AND g.group_id = $5"
    );
    let (count,): (i64,) = as_reader(sql, &scope)
        .bind(group.0)
        .fetch_one(tx.conn())
        .await?;
    number(count)
}

pub(super) async fn space_name(tx: &mut WorkspaceTx, space: SpaceId) -> Result<SpaceName, DbError> {
    let place = place_of(tx, (space, None)).await?;
    place.space.ok_or(Refusal::NO_SPACE.into())
}
