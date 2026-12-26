//! Who can open a page or a space, for whoever can open it themselves.

use uuid::Uuid;
use zettel_api::{
    AccessEntry, AccessListId, AccessSource, Grantee, GroupId, PageId, PageSharing,
    SpaceAccessEntry, SpaceId, SpaceSharing, UserId,
};

use super::{PageList, as_reader, chain_cte, readable_cte};
use crate::codec::decode;
use crate::{Db, DbError, PageAccess, Refusal, Scope};

/// One line for everybody who is on a list, or on one that it adds to: the highest level they are given,
/// and the nearest list that gives it. `$5` is the list, `$6` the one that belongs to the page itself.
///
/// What a line comes from has no id and no name here if the reader cannot open it, so nothing further on
/// can give them away. A guest is shown with what they can do, which is never more than `edit`.
const ENTRIES: &str = concat!(
    readable_cte!(),
    ", ",
    chain_cte!("$5"),
    ", given AS (
       SELECT DISTINCT ON (g.user_id, g.group_id)
              g.user_id, g.group_id, g.level, c.id AS list, c.page_id, c.space_id,
              max(g.level) FILTER (WHERE c.id = $6) OVER (PARTITION BY g.user_id, g.group_id) AS direct
         FROM chain c
         CROSS JOIN LATERAL (
           SELECT a.user_id, a.group_id,
                  CASE m.role WHEN 'guest' THEN LEAST(a.level, 30) ELSE a.level END::smallint AS level
             FROM access_grants a
             LEFT JOIN memberships m ON m.workspace_id = $1 AND m.user_id = a.user_id
            WHERE a.workspace_id = $1 AND a.access_list_id = c.id) g
        ORDER BY g.user_id, g.group_id, g.level DESC, c.distance
     )
     SELECT g.user_id, g.group_id, coalesce(u.display_name, gr.name, w.name) AS name, g.level,
            g.direct, g.list IS NOT DISTINCT FROM $6 AS is_own, g.page_id IS NOT NULL AS is_page,
            CASE WHEN r.id IS NOT NULL THEN g.page_id END AS page_id,
            CASE WHEN r.id IS NOT NULL THEN p.title END AS page_title,
            CASE WHEN r.id IS NOT NULL THEN g.space_id END AS space_id,
            CASE WHEN r.id IS NOT NULL THEN s.name END AS space_name
       FROM given g
       JOIN workspaces w ON w.id = $1
       JOIN spaces s ON s.workspace_id = $1 AND s.id = g.space_id
       LEFT JOIN pages p ON p.workspace_id = $1 AND p.id = g.page_id
       LEFT JOIN users u ON u.id = g.user_id
       LEFT JOIN groups gr ON gr.workspace_id = $1 AND gr.id = g.group_id
       LEFT JOIN readable r ON r.id = g.list
      WHERE EXISTS (SELECT 1 FROM readable WHERE id = $5)
      ORDER BY g.level DESC, g.user_id IS NOT NULL, g.group_id IS NOT NULL,
               lower(coalesce(u.display_name, gr.name)), g.user_id, g.group_id"
);

#[derive(sqlx::FromRow)]
struct EntryRow {
    user_id: Option<Uuid>,
    group_id: Option<Uuid>,
    name: String,
    level: i16,
    direct: Option<i16>,
    is_own: bool,
    is_page: bool,
    page_id: Option<Uuid>,
    page_title: Option<String>,
    space_id: Option<Uuid>,
    space_name: Option<String>,
}

impl EntryRow {
    fn grantee(&self) -> Grantee {
        match (self.user_id, self.group_id) {
            (Some(user), _) => Grantee::User {
                user_id: UserId(user),
            },
            (None, Some(group)) => Grantee::Group {
                group_id: GroupId(group),
            },
            (None, None) => Grantee::Everyone,
        }
    }

    fn source(&self) -> Result<AccessSource, DbError> {
        if self.is_own {
            return Ok(AccessSource::ThisPage);
        }
        if self.is_page {
            return match (self.page_id, &self.page_title) {
                (Some(page), Some(title)) => Ok(AccessSource::Page {
                    page_id: PageId(page),
                    title: decode(title.clone())?,
                }),
                _ => Ok(AccessSource::HiddenPage),
            };
        }
        match (self.space_id, &self.space_name) {
            (Some(space), Some(name)) => Ok(AccessSource::Space {
                space_id: SpaceId(space),
                name: decode(name.clone())?,
            }),
            _ => Ok(AccessSource::HiddenSpace),
        }
    }
}

impl TryFrom<EntryRow> for AccessEntry {
    type Error = DbError;

    fn try_from(row: EntryRow) -> Result<Self, DbError> {
        Ok(Self {
            grantee: row.grantee(),
            level: decode(row.level)?,
            source: row.source()?,
            direct: row.direct.map(decode).transpose()?,
            name: row.name,
        })
    }
}

impl TryFrom<EntryRow> for SpaceAccessEntry {
    type Error = DbError;

    fn try_from(row: EntryRow) -> Result<Self, DbError> {
        Ok(Self {
            grantee: row.grantee(),
            level: decode(row.level)?,
            name: row.name,
        })
    }
}

/// The list that belongs to the page itself, if it has one.
fn own_list(list: PageList) -> Option<AccessListId> {
    match list {
        PageList::Inherited(_) => None,
        PageList::Extended { own, .. } | PageList::Restricted(own) => Some(own),
    }
}

impl Db {
    /// Who can open a page, and why. A page or a space above it that the reader cannot open is not named.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn page_sharing(&self, access: &PageAccess) -> Result<PageSharing, DbError> {
        let own = own_list(access.list());
        let entries = self.entries(access.scope(), access.list().effective(), own);
        Ok(PageSharing {
            mode: access.list().mode(),
            entries: entries.await?,
        })
    }

    /// Who can open a space, and with it every page in it that has no access list of its own.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_SPACE`] if there is no such space or the caller cannot open it. Otherwise fails if a
    /// query fails.
    pub async fn space_sharing(
        &self,
        scope: &Scope,
        space: SpaceId,
    ) -> Result<SpaceSharing, DbError> {
        let list: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM access_lists
              WHERE workspace_id = $1 AND space_id = $2 AND page_id IS NULL",
        )
        .bind(scope.workspace_id().0)
        .bind(space.0)
        .fetch_optional(&self.pool)
        .await?;
        let list = AccessListId(list.ok_or(Refusal::NO_SPACE)?);
        let entries: Vec<SpaceAccessEntry> = self.entries(scope, list, None).await?;
        // Whoever can open it is on its list, in one way or another.
        if entries.is_empty() {
            return Err(Refusal::NO_SPACE.into());
        }
        Ok(SpaceSharing { entries })
    }

    /// Empty for a reader who cannot open what has the list.
    async fn entries<Entry>(
        &self,
        reader: &Scope,
        list: AccessListId,
        own: Option<AccessListId>,
    ) -> Result<Vec<Entry>, DbError>
    where
        Entry: TryFrom<EntryRow, Error = DbError>,
    {
        let rows: Vec<EntryRow> = as_reader(ENTRIES, reader)
            .bind(list.0)
            .bind(own.map(|own| own.0))
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().map(Entry::try_from).collect()
    }
}
