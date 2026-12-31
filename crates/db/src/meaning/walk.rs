//! Going through what is stored where the disk of Postgres has lost some of it.
//!
//! Postgres gives a whole statement up for one row that it cannot read. So whoever asks about many pages asks about halves of
//! them then, and about halves of those, until the page is alone that is in the way. The pages are always named by their own
//! table, never by what is damaged.

use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{PageId, WorkspaceId};
use zettel_meaning::MadeBy;

use super::stored::StoredRow;
use crate::inspect::is_unreadable;
use crate::tree::part;
use crate::{Db, DbError};

/// How many pages are looked at by one statement.
const PART: i64 = if cfg!(test) { 3 } else { 500 };

#[derive(FromRow)]
struct Kept {
    page_id: Uuid,
    #[sqlx(flatten)]
    stored: StoredRow,
}

/// What came of asking about each of some pages.
enum Asked<T> {
    Told(Vec<T>),
    /// Postgres cannot read what is stored of this one.
    Unreadable(PageId),
}

/// The pages that are still to be asked about, in their order.
struct Halves<'a> {
    left: Vec<&'a [PageId]>,
}

impl<'a> Halves<'a> {
    fn of(pages: &'a [PageId]) -> Self {
        Self { left: vec![pages] }
    }

    fn next(&mut self) -> Option<&'a [PageId]> {
        self.left.pop()
    }

    /// What came of asking about `pages`. `None` if that failed for the disk: then their halves are next.
    fn judge<T>(
        &mut self,
        pages: &'a [PageId],
        told: Result<Vec<T>, DbError>,
    ) -> Result<Option<Asked<T>>, DbError> {
        match told {
            Ok(told) => Ok(Some(Asked::Told(told))),
            Err(error) if !is_unreadable(&error) => Err(error),
            Err(_unreadable) => {
                if let [page] = pages {
                    return Ok(Some(Asked::Unreadable(*page)));
                }
                let (first, rest) = pages.split_at(pages.len() / 2);
                let halves = [rest, first].into_iter().filter(|half| !half.is_empty());
                self.left.extend(halves);
                Ok(None)
            }
        }
    }
}

impl Db {
    /// Pages that this model has not read as they are now, the last edited first, up to `limit` of them. None of a
    /// workspace that was deleted. One of which the database cannot read what is stored is among them.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn pages_without_meaning(
        &self,
        workspace: WorkspaceId,
        made_by: MadeBy,
        limit: usize,
    ) -> Result<Vec<PageId>, DbError> {
        match self.unread_at_once(workspace, made_by, limit).await {
            Err(error) if is_unreadable(&error) => {
                self.unread_part_by_part(workspace, made_by, limit).await
            }
            unread => unread,
        }
    }

    async fn unread_at_once(
        &self,
        workspace: WorkspaceId,
        made_by: MadeBy,
        limit: usize,
    ) -> Result<Vec<PageId>, DbError> {
        let pages: Vec<Uuid> = sqlx::query_scalar(
            "SELECT p.id FROM pages p
               LEFT JOIN page_meaning m ON m.workspace_id = $1 AND m.page_id = p.id
              WHERE p.workspace_id = (SELECT id FROM workspaces WHERE id = $1 AND deleted_at IS NULL)
                AND p.trashed_at IS NULL
                AND (m.page_id IS NULL OR m.search_version <> p.search_version OR m.made_by <> $2)
              ORDER BY p.updated_at DESC, p.id DESC LIMIT $3",
        )
        .bind(workspace.0)
        .bind(&made_by.to_stored()[..])
        .bind(i64::try_from(limit).unwrap_or(i64::MAX))
        .fetch_all(&self.pool)
        .await?;
        Ok(pages.into_iter().map(PageId).collect())
    }

    async fn unread_part_by_part(
        &self,
        workspace: WorkspaceId,
        made_by: MadeBy,
        limit: usize,
    ) -> Result<Vec<PageId>, DbError> {
        let live: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM pages
              WHERE workspace_id = (SELECT id FROM workspaces WHERE id = $1 AND deleted_at IS NULL)
                AND trashed_at IS NULL ORDER BY updated_at DESC, id DESC",
        )
        .bind(workspace.0)
        .fetch_all(&self.pool)
        .await?;
        let live: Vec<PageId> = live.into_iter().map(PageId).collect();
        let mut unread = Vec::new();
        for pages in live.chunks(usize::try_from(PART).unwrap_or(1)) {
            let mut halves = Halves::of(pages);
            while let Some(pages) = halves.next() {
                let told = self.unread_among(workspace, pages, made_by).await;
                match halves.judge(pages, told)? {
                    Some(Asked::Told(pages)) => unread.extend(pages),
                    Some(Asked::Unreadable(page)) => unread.push(page),
                    None => {}
                }
            }
            if unread.len() >= limit {
                break;
            }
        }
        unread.truncate(limit);
        Ok(unread)
    }

    async fn unread_among(
        &self,
        workspace: WorkspaceId,
        pages: &[PageId],
        made_by: MadeBy,
    ) -> Result<Vec<PageId>, DbError> {
        // By its key alone, or Postgres would read the whole table for a few of its rows.
        let unread: Vec<Uuid> = sqlx::query_scalar(
            "SELECT p.id FROM unnest($2::uuid[]) WITH ORDINALITY AS asked (id, place)
               JOIN pages p ON p.workspace_id = $1 AND p.id = asked.id
               LEFT JOIN LATERAL (
                 SELECT search_version, made_by FROM page_meaning
                  WHERE workspace_id = $1 AND page_id = asked.id OFFSET 0) m ON TRUE
              WHERE m.search_version IS DISTINCT FROM p.search_version OR m.made_by IS DISTINCT FROM $3
              ORDER BY asked.place",
        )
        .bind(workspace.0)
        .bind(crate::codec::uuids(pages))
        .bind(&made_by.to_stored()[..])
        .fetch_all(&self.pool)
        .await?;
        Ok(unread.into_iter().map(PageId).collect())
    }

    /// Looks through a part of what is stored for a workspace, after `after`. Gives the last page of the part, and those of
    /// which what is stored cannot be read: by Postgres, or by us. `None` after the last part.
    ///
    /// # Errors
    ///
    /// Fails if the query fails for another reason than the disk.
    pub async fn damaged_meanings(
        &self,
        workspace: WorkspaceId,
        after: Option<PageId>,
    ) -> Result<Option<(PageId, Vec<PageId>)>, DbError> {
        let pages: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM pages WHERE workspace_id = $1 AND id > $2 ORDER BY id LIMIT $3",
        )
        .bind(workspace.0)
        .bind(part::after(after.map(|page| page.0)))
        .bind(PART)
        .fetch_all(&self.pool)
        .await?;
        let pages: Vec<PageId> = pages.into_iter().map(PageId).collect();
        let Some(last) = pages.last() else {
            return Ok(None);
        };
        let mut damaged = Vec::new();
        let mut halves = Halves::of(&pages);
        while let Some(pages) = halves.next() {
            let told = self.kept_of(workspace, pages).await;
            match halves.judge(pages, told)? {
                Some(Asked::Told(kept)) => {
                    let kept = kept.iter().filter(|kept| kept.stored.inspect().is_err());
                    damaged.extend(kept.map(|kept| PageId(kept.page_id)));
                }
                Some(Asked::Unreadable(page)) => damaged.push(page),
                None => {}
            }
        }
        Ok(Some((*last, damaged)))
    }

    async fn kept_of(
        &self,
        workspace: WorkspaceId,
        pages: &[PageId],
    ) -> Result<Vec<Kept>, DbError> {
        let kept = sqlx::query_as(
            "SELECT m.* FROM unnest($2::uuid[]) AS asked (id)
              CROSS JOIN LATERAL (
                SELECT page_id, made_by, of_text, of_comments FROM page_meaning
                 WHERE workspace_id = $1 AND page_id = asked.id OFFSET 0) m",
        )
        .bind(workspace.0)
        .bind(crate::codec::uuids(pages));
        Ok(kept.fetch_all(&self.pool).await?)
    }
}
