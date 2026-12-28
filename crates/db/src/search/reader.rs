//! What a search has to know about whoever searches, before it looks into the index.

use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{PageId, UserId, WorkspaceRole};

use super::uuids;
use crate::access::{as_reader, readable_cte};
use crate::{Db, DbError, ReadableLists, Scope};

/// How many favourites count.
const FAVORITES: i64 = 1000;

/// Somebody who searches, at one moment.
#[derive(Debug, Clone)]
pub struct Searcher {
    pub lists: ReadableLists,
    pub own: Vec<OwnPage>,
    /// The names of the members, if this one may know them. A guest may not, nor a program for one space.
    pub people: Vec<(UserId, String)>,
}

/// A page that somebody visited or marked. They may not be able to read it any more.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OwnPage {
    pub page: PageId,
    /// How often, as of the last time, and when that was.
    pub visits: Option<(f32, OffsetDateTime)>,
    pub is_favorite: bool,
}

/// The readable pages below those in `$5`.
///
/// **It looks at no page that the caller cannot read, but for those above one that they can.** How long it takes
/// would tell how many there are. So it does not go down through all pages. A page is on the list of the one above it,
/// or a list begins with it. So it goes down where the list stays the same, and from each page with which a readable
/// list begins it goes up, to see whether one of `$5` is there.
///
/// `OFFSET 0` keeps each of these steps a look into an index for one page. Otherwise Postgres may read all pages of
/// the workspace instead, when it expects many.
macro_rules! below {
    () => {
        concat!(
            readable_cte!(),
            ", roots AS MATERIALIZED (
               SELECT id, access_list_id FROM pages
                WHERE workspace_id = $1 AND id = ANY($5) AND trashed_at IS NULL
                  AND access_list_id IN (SELECT id FROM readable)
             ), begins AS MATERIALIZED (
               SELECT p.id, p.access_list_id, p.parent_id FROM readable
                CROSS JOIN LATERAL (
                  SELECT p.id, p.access_list_id, p.parent_id
                    FROM access_lists l JOIN pages p ON p.workspace_id = $1 AND p.id = l.page_id
                   WHERE l.workspace_id = $1 AND l.id = readable.id AND p.trashed_at IS NULL OFFSET 0) p
                WHERE EXISTS (SELECT 1 FROM roots)
             ), above AS (
               SELECT id, parent_id AS at FROM begins
               UNION ALL
               SELECT above.id, p.parent_id FROM above
                CROSS JOIN LATERAL (SELECT parent_id FROM pages
                                     WHERE workspace_id = $1 AND id = above.at OFFSET 0) p
                WHERE above.at NOT IN (SELECT id FROM roots)
             ), below AS (
               SELECT p.id, p.access_list_id FROM roots
                CROSS JOIN LATERAL (
                  SELECT id, access_list_id FROM pages
                   WHERE workspace_id = $1 AND parent_id = roots.id AND access_list_id = roots.access_list_id
                     AND trashed_at IS NULL OFFSET 0) p
               UNION
               SELECT id, access_list_id FROM begins
                WHERE id IN (SELECT id FROM above WHERE at IN (SELECT id FROM roots))
               UNION
               SELECT p.id, p.access_list_id FROM below
                CROSS JOIN LATERAL (
                  SELECT id, access_list_id FROM pages
                   WHERE workspace_id = $1 AND parent_id = below.id AND access_list_id = below.access_list_id
                     AND trashed_at IS NULL OFFSET 0) p
             ) SELECT id FROM below"
        )
    };
}

type OwnRow = (Uuid, Option<f32>, Option<OffsetDateTime>, bool);

impl Db {
    /// Reads all that a search needs to know of the caller.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn searcher(&self, scope: &Scope) -> Result<Searcher, DbError> {
        let (lists, own, people) = tokio::try_join!(
            self.readable_lists(scope),
            self.own_pages(scope),
            self.people(scope)
        )?;
        Ok(Searcher { lists, own, people })
    }

    async fn own_pages(&self, scope: &Scope) -> Result<Vec<OwnPage>, DbError> {
        let rows: Vec<OwnRow> = sqlx::query_as(
            "SELECT coalesce(v.page_id, f.page_id), v.score, v.visited_at, f.page_id IS NOT NULL
               FROM (SELECT page_id, score, visited_at FROM page_visits
                      WHERE workspace_id = $1 AND user_id = $2) v
               FULL JOIN (SELECT page_id FROM page_favorites
                           WHERE workspace_id = $1 AND user_id = $2 ORDER BY position, page_id LIMIT $3) f
                 ON f.page_id = v.page_id",
        )
        .bind(scope.workspace_id().0)
        .bind(scope.user_id().0)
        .bind(FAVORITES)
        .fetch_all(&self.pool)
        .await?;
        let own = rows
            .into_iter()
            .map(|(page, score, at, is_favorite)| OwnPage {
                page: PageId(page),
                visits: score.zip(at),
                is_favorite,
            });
        Ok(own.collect())
    }

    async fn people(&self, scope: &Scope) -> Result<Vec<(UserId, String)>, DbError> {
        if scope.is_confined() || scope.require(WorkspaceRole::Member).is_err() {
            return Ok(Vec::new());
        }
        let rows: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT m.user_id, u.display_name FROM memberships m JOIN users u ON u.id = m.user_id
              WHERE m.workspace_id = $1",
        )
        .bind(scope.workspace_id().0)
        .fetch_all(&self.pool)
        .await?;
        let rows = rows.into_iter();
        Ok(rows.map(|(user, name)| (UserId(user), name)).collect())
    }

    /// The live pages below any of `roots`, at any depth, that the caller can read. Nothing for a root that they
    /// cannot read.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn pages_below(
        &self,
        scope: &Scope,
        roots: &[PageId],
    ) -> Result<Vec<PageId>, DbError> {
        let rows = as_reader::<(Uuid,)>(below!(), scope).bind(uuids(roots));
        let rows = rows.fetch_all(&self.pool).await?;
        Ok(rows.into_iter().map(|(page,)| PageId(page)).collect())
    }

    /// How many live pages the caller can read.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn count_readable(&self, scope: &Scope) -> Result<u32, DbError> {
        let sql = concat!(
            readable_cte!(),
            "SELECT count(*) FROM pages p
              WHERE p.workspace_id = $1 AND p.trashed_at IS NULL
                AND p.access_list_id IN (SELECT id FROM readable)"
        );
        let (count,): (i64,) = as_reader(sql, scope).fetch_one(&self.pool).await?;
        crate::codec::decode(count)
    }
}

#[cfg(test)]
#[path = "reader_tests.rs"]
pub(crate) mod tests;
