//! Looks at things as they are at this moment of a transaction.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::anyhow;
use sqlx::FromRow;
use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    AccessLevel, AccessListId, Grantee, GroupId, GroupName, PageId, PageTitle, PublicLinksSwitch,
    SpaceId, SpaceName, TagId, TagName, UserId,
};

use super::deed::{Hidden, Label, Mark, Opens, People, Place, Reader, Readers, Tagged, Who};
use crate::access::{as_person, as_reader, chain_cte, people_cte, readable_cte};
use crate::codec::decode;
use crate::public::shows_page_cte;
use crate::tags::{lists_with_tag, seen_tags};
use crate::write::WorkspaceTx;
use crate::{Constraint, DbError, Refusal, Scope};

/// How many titles of a path are named, the nearest ones.
const TITLES: i32 = 5;

fn size(count: usize) -> Result<u32, DbError> {
    u32::try_from(count).map_err(|error| DbError::Internal(error.into()))
}

fn number(count: i64) -> Result<u32, DbError> {
    u32::try_from(count).map_err(|error| DbError::Internal(error.into()))
}

/// Everybody who can read what this list decides about, with what they may do.
pub(super) async fn people_on(tx: &mut WorkspaceTx, list: AccessListId) -> Result<People, DbError> {
    people_on_any(tx, &[list.0]).await
}

/// Everybody who can read what one of these lists decides about, with the most that they may do.
pub(super) async fn people_on_any(tx: &mut WorkspaceTx, lists: &[Uuid]) -> Result<People, DbError> {
    let people: Vec<(Uuid, bool, i16)> = sqlx::query_as(concat!(
        "WITH RECURSIVE ",
        chain_cte!("ANY($2)"),
        ", ",
        people_cte!(),
        " SELECT user_id, is_guest, level FROM people"
    ))
    .bind(tx.scope().workspace_id().0)
    .bind(lists)
    .fetch_all(tx.conn())
    .await?;
    let people = people.into_iter().map(|(id, is_guest, level)| {
        let level = decode(level)?;
        Ok((id, Reader { is_guest, level }))
    });
    people.collect()
}

/// Whether a public link shows a page.
pub(super) async fn is_public(tx: &mut WorkspaceTx, page: PageId) -> Result<bool, DbError> {
    if tx.scope().public_links() == PublicLinksSwitch::Off {
        return Ok(false);
    }
    let shown = sqlx::query_scalar(concat!(
        "WITH RECURSIVE ",
        shows_page_cte!("$2"),
        " SELECT EXISTS (SELECT 1 FROM public)"
    ))
    .bind(tx.scope().workspace_id().0)
    .bind(page.0)
    .fetch_one(tx.conn())
    .await?;
    Ok(shown)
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

/// Something with a name, among others in the same place.
#[derive(Debug, FromRow)]
struct NameRow {
    id: Uuid,
    name: String,
    created_at: OffsetDateTime,
}

/// The name of the one with `id`, and which one it is of all `rows` that look like it. They come from the
/// oldest. `None` if it is not among them.
fn label<T>(
    rows: &[&NameRow],
    id: Uuid,
    look: impl Fn(&str) -> String,
) -> Result<Option<Label<T>>, DbError>
where
    T: TryFrom<String>,
    T::Error: std::error::Error + Send + Sync + 'static,
{
    let Some(own) = rows.iter().find(|row| row.id == id) else {
        return Ok(None);
    };
    let looks = look(&own.name);
    let alike = rows.iter().filter(|row| look(&row.name) == looks);
    let alike: Vec<Uuid> = alike.map(|row| row.id).collect();
    let nth = alike.iter().take_while(|twin| **twin != id).count();
    let mark = (alike.len() > 1).then(|| {
        Ok::<_, DbError>(Mark::Twin {
            nth: size(nth.saturating_add(1))?,
            of: size(alike.len())?,
            made: own.created_at.into(),
        })
    });
    Ok(Some(Label {
        name: decode(own.name.clone())?,
        mark: mark.transpose()?,
    }))
}

/// A page above another one, or beside one that is.
#[derive(FromRow)]
struct TitleRow {
    distance: i32,
    /// The one above, and not one beside it.
    is_it: bool,
    has_parent: bool,
    #[sqlx(flatten)]
    page: NameRow,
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
               SELECT p.id, p.parent_id, p.space_id, p.trashed_at IS NULL AS is_live, 1 AS distance
                 FROM pages p WHERE p.workspace_id = $1 AND p.id = $5
               UNION ALL
               SELECT p.id, p.parent_id, p.space_id, p.trashed_at IS NULL, up.distance + 1 FROM up
                 JOIN pages p ON p.workspace_id = $1 AND p.id = up.parent_id
                WHERE up.distance < $6
             ), beside AS (
               SELECT up.distance, up.id AS it, up.is_live, s.id FROM up
                 JOIN pages s ON s.workspace_id = $1 AND s.parent_id = up.parent_id
               UNION ALL
               SELECT up.distance, up.id, up.is_live, s.id FROM up
                 JOIN pages s ON s.workspace_id = $1 AND s.parent_id IS NULL AND s.space_id = up.space_id
                WHERE up.parent_id IS NULL
             ) SELECT b.distance, p.id = b.it AS is_it, p.parent_id IS NOT NULL AS has_parent,
                      p.id, p.title AS name, p.created_at
                 FROM beside b JOIN pages p ON p.workspace_id = $1 AND p.id = b.id
                WHERE (p.trashed_at IS NULL) = b.is_live
                  AND p.access_list_id IN (SELECT id FROM readable)
                ORDER BY b.distance, p.created_at, p.id"
        ),
        &scope,
    );
    let rows = rows.bind(page.map(|page| page.0)).bind(TITLES);
    let rows = rows.fetch_all(tx.conn()).await?;
    let mut titles: Vec<Label<PageTitle>> = Vec::new();
    let mut is_cut = false;
    let mut made = None;
    for (level, beside) in (1..).zip(rows.chunk_by(|one, other| one.distance == other.distance)) {
        // Somebody may see what is beside a page, and not the page.
        let own = beside.iter().find(|row| row.is_it && row.distance == level);
        let Some(own) = own else {
            break;
        };
        let names: Vec<_> = beside.iter().map(|row| &row.page).collect();
        titles.extend(label(&names, own.page.id, |title| {
            scope.look_of_title(title)
        })?);
        is_cut = own.has_parent;
        made = Some(own.page.created_at.into());
    }
    let space = label_of_space(tx, space).await?;
    if let (true, Some(top)) = (is_cut || space.is_none(), titles.last_mut()) {
        top.mark = top.mark.or(made.map(Mark::Made));
    }
    titles.reverse();
    Ok(Place {
        space,
        is_cut,
        titles,
    })
}

/// `None` if the caller cannot open it.
async fn label_of_space(
    tx: &mut WorkspaceTx,
    space: SpaceId,
) -> Result<Option<Label<SpaceName>>, DbError> {
    let scope = tx.scope().clone();
    let spaces = as_reader::<NameRow>(
        concat!(
            readable_cte!(),
            "SELECT s.id, s.name, s.created_at FROM spaces s
               JOIN access_lists top ON top.workspace_id = $1 AND top.space_id = s.id
                                    AND top.page_id IS NULL
               JOIN readable r ON r.id = top.id
              WHERE s.workspace_id = $1 ORDER BY s.created_at, s.id"
        ),
        &scope,
    );
    let spaces = spaces.fetch_all(tx.conn()).await?;
    let spaces: Vec<_> = spaces.iter().collect();
    label(&spaces, space.0, |name| scope.look_of_title(name))
}

pub(super) async fn label_of_group(
    tx: &mut WorkspaceTx,
    group: GroupId,
) -> Result<Label<GroupName>, DbError> {
    let groups: Vec<NameRow> = sqlx::query_as(
        "SELECT id, name, created_at FROM groups WHERE workspace_id = $1 ORDER BY created_at, id",
    )
    .bind(tx.scope().workspace_id().0)
    .fetch_all(tx.conn())
    .await?;
    let groups: Vec<_> = groups.iter().collect();
    let found = label(&groups, group.0, |name| tx.scope().look_of_name(name))?;
    found.ok_or(crate::tenancy::NO_GROUP.into())
}

/// One of the tags that the caller knows of. That there is another one which looks like it on a page that they
/// cannot open is not said.
pub(super) async fn label_of_tag(
    tx: &mut WorkspaceTx,
    tag: TagId,
) -> Result<Label<TagName>, DbError> {
    let scope = tx.scope().clone();
    // An id of ours says when it was made.
    let tags = as_reader::<NameRow>(
        concat!(
            seen_tags!(),
            "SELECT id, name, coalesce(uuid_extract_timestamp(id), 'epoch') AS created_at FROM seen
              ORDER BY created_at, id"
        ),
        &scope,
    );
    let tags = tags.fetch_all(tx.conn()).await?;
    let tags: Vec<_> = tags.iter().collect();
    let found = label(&tags, tag.0, |name| scope.look_of_name(name))?;
    found.ok_or(Constraint::TagUnknown.refusal().into())
}

/// Everybody who knows of a tag: the members who are no guests, and the guests who can read a page with it.
pub(super) async fn who_sees(tx: &mut WorkspaceTx, tag: TagId) -> Result<Readers, DbError> {
    let all = members(tx, None).await?;
    let workspace = tx.scope().workspace_id();
    let lists = lists_with_tag(tx.conn(), workspace, tag).await?;
    let guests = Readers::of(&people_on_any(tx, &lists).await?).guests;
    Ok(Readers {
        people: all.people.saturating_sub(all.guests).saturating_add(guests),
        guests,
        // A visitor sees no tags.
        is_public: false,
    })
}

/// Pages that were deleted and are not removed yet do not count.
pub(super) async fn pages_with(tx: &mut WorkspaceTx, tag: TagId) -> Result<Tagged, DbError> {
    let scope = tx.scope().clone();
    let sql = concat!(
        readable_cte!(),
        "SELECT count(*) FILTER (WHERE is_seen), count(*) FILTER (WHERE is_seen AND is_trashed), count(*)
           FROM (SELECT p.access_list_id IN (SELECT id FROM readable), p.trashed_at IS NOT NULL
                   FROM property_values v JOIN pages p ON p.workspace_id = $1 AND p.id = v.page_id
                  WHERE v.workspace_id = $1 AND v.option_id = $5
                    AND NOT EXISTS (SELECT 1 FROM access_lists l WHERE l.workspace_id = $1
                                       AND l.id = p.access_list_id AND l.deleted_at IS NOT NULL)) AS page (is_seen, is_trashed)"
    );
    let (seen, trashed, all): (i64, i64, i64) = as_reader(sql, &scope)
        .bind(tag.0)
        .fetch_one(tx.conn())
        .await?;
    Ok(Tagged {
        seen: number(seen)?,
        trashed: number(trashed)?,
        hidden: hidden_from(&scope, seen < all),
    })
}

/// Whose fault it is that something is not seen, if anything is not.
fn hidden_from(scope: &Scope, hides_some: bool) -> Hidden {
    match (hides_some, scope.is_confined()) {
        (false, _) => Hidden::Nothing,
        (true, false) => Hidden::FromThePerson,
        (true, true) => Hidden::FromTheProgram,
    }
}

/// Which pages below one go along with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Along {
    /// Those that are in the trash because of `root`, or without one those that are not in the trash.
    All { root: Option<PageId> },
    /// Those that are read by whoever reads it: not one that stands alone, or what is below that.
    Followers,
}

/// What goes along with a page.
#[derive(Debug)]
pub(super) struct Below {
    /// How many the caller can see.
    pub(super) seen: u32,
    pub(super) hidden: Hidden,
    /// The lists that decide about all of them.
    pub(super) lists: Vec<Uuid>,
}

pub(super) async fn below(
    tx: &mut WorkspaceTx,
    page: PageId,
    along: Along,
) -> Result<Below, DbError> {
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
         ) SELECT count(*) FILTER (WHERE access_list_id IN (SELECT id FROM readable)),
                  count(*) FILTER (WHERE access_list_id NOT IN (SELECT id FROM readable)) > 0,
                  coalesce(array_agg(DISTINCT access_list_id), '{}')
             FROM sub WHERE access_list_id IS NOT NULL"
    );
    let (seen, hides_some, lists): (i64, bool, Vec<Uuid>) = as_reader(sql, &scope)
        .bind(page.0)
        .bind(root.map(|root| root.0))
        .bind(follows)
        .fetch_one(tx.conn())
        .await?;
    Ok(Below {
        seen: number(seen)?,
        hidden: hidden_from(&scope, hides_some),
        lists,
    })
}

/// The lists that decide about these pages.
pub(super) async fn lists_of_pages(
    tx: &mut WorkspaceTx,
    pages: &[Uuid],
) -> Result<Vec<Uuid>, DbError> {
    let lists = sqlx::query_scalar(
        "SELECT DISTINCT access_list_id FROM pages WHERE workspace_id = $1 AND id = ANY($2)",
    );
    let lists = lists.bind(tx.scope().workspace_id().0).bind(pages);
    Ok(lists.fetch_all(tx.conn()).await?)
}

/// Everybody in the workspace, or those in a group.
pub(super) async fn members(
    tx: &mut WorkspaceTx,
    group: Option<GroupId>,
) -> Result<Readers, DbError> {
    let (people, guests): (i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE m.role = 'guest') FROM memberships m
          WHERE m.workspace_id = $1
            AND ($2::uuid IS NULL OR EXISTS (
                  SELECT 1 FROM group_members gm
                   WHERE gm.workspace_id = $1 AND gm.group_id = $2 AND gm.user_id = m.user_id))",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(group.map(|group| group.0))
    .fetch_one(tx.conn())
    .await?;
    Ok(Readers {
        people: number(people)?,
        guests: number(guests)?,
        is_public: false,
    })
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
            let name = label_of_group(tx, group_id).await?;
            let people = members(tx, Some(group_id)).await?;
            Ok(Who::Group { name, people })
        }
    }
}

const LISTS: &str = concat!(readable_cte!(), "SELECT id, level FROM readable");

/// The access lists of which somebody can read what they decide about, with their level.
pub(super) async fn lists_of(tx: &mut WorkspaceTx, user: UserId) -> Result<Lists, DbError> {
    let workspace = tx.scope().workspace_id();
    let theirs = as_person(LISTS, workspace, user, AccessLevel::Full);
    let theirs: Vec<(Uuid, i16)> = theirs.fetch_all(tx.conn()).await?;
    Ok(theirs.into_iter().collect())
}

/// Those of the caller.
pub(super) async fn seen_lists(tx: &mut WorkspaceTx) -> Result<BTreeSet<Uuid>, DbError> {
    let scope = tx.scope().clone();
    let lists: Vec<(Uuid, i16)> = as_reader(LISTS, &scope).fetch_all(tx.conn()).await?;
    Ok(lists.into_iter().map(|(list, _)| list).collect())
}

/// The level that somebody has on each access list. Only which one is higher matters here.
pub(super) type Lists = BTreeMap<Uuid, i16>;

/// On how many live pages somebody can do more or less, after a change to `now` from `before`, among those
/// that `seen` decide about.
pub(super) async fn opens(
    tx: &mut WorkspaceTx,
    before: &Lists,
    now: &Lists,
    seen: &BTreeSet<Uuid>,
) -> Result<Opens, DbError> {
    // Those that are on both, and on which the level of `these` is higher.
    let higher = |these: &Lists, those: &Lists| {
        let higher = these.iter().filter(|(list, level)| {
            let other = those.get(*list);
            other.is_some_and(|other| other < *level)
        });
        higher
            .map(|(list, _)| *list)
            .filter(|list| seen.contains(list))
            .collect::<Vec<_>>()
    };
    let only = |these: &Lists, those: &Lists| {
        let only = these.keys();
        let only = only.filter(|list| !those.contains_key(*list) && seen.contains(*list));
        only.copied().collect::<Vec<_>>()
    };
    let (new, gone, more, less): (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE access_list_id = ANY($2)),
                count(*) FILTER (WHERE access_list_id = ANY($3)),
                count(*) FILTER (WHERE access_list_id = ANY($4)),
                count(*) FILTER (WHERE access_list_id = ANY($5))
           FROM pages WHERE workspace_id = $1 AND trashed_at IS NULL",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(only(now, before))
    .bind(only(before, now))
    .bind(higher(now, before))
    .bind(higher(before, now))
    .fetch_one(tx.conn())
    .await?;
    Ok(Opens {
        new: number(new)?,
        gone: number(gone)?,
        more: number(more)?,
        less: number(less)?,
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

pub(super) async fn space_label(
    tx: &mut WorkspaceTx,
    space: SpaceId,
) -> Result<Label<SpaceName>, DbError> {
    let label = label_of_space(tx, space).await?;
    label.ok_or(Refusal::NO_SPACE.into())
}
