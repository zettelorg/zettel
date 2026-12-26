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

    /// The live pages below any of `roots`, at any depth, whether the caller can read them or not. Nothing for
    /// a root that they cannot read.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn pages_below(
        &self,
        scope: &Scope,
        roots: &[PageId],
    ) -> Result<Vec<PageId>, DbError> {
        // `UNION`, because one root may be below another.
        let sql = concat!(
            readable_cte!(),
            ", below AS (
               SELECT p.id FROM pages r JOIN pages p ON p.parent_id = r.id AND p.workspace_id = $1
                WHERE r.workspace_id = $1 AND r.id = ANY($5) AND r.trashed_at IS NULL
                  AND r.access_list_id IN (SELECT id FROM readable) AND p.trashed_at IS NULL
               UNION
               SELECT p.id FROM below JOIN pages p ON p.parent_id = below.id AND p.workspace_id = $1
                WHERE p.trashed_at IS NULL
             ) SELECT id FROM below"
        );
        let rows = as_reader::<(Uuid,)>(sql, scope).bind(uuids(roots));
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
