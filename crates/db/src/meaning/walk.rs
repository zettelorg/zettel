//! Going through what is stored where the disk of Postgres has lost some of it.
//!
//! Postgres gives a whole statement up for one row that it cannot read. So whoever asks about many pages asks about halves of
//! them then, and about halves of those, until the page is alone that is in the way. The pages are always named by their own
//! table, never by what is damaged.

use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{PageId, WorkspaceId};
use zettel_meaning::MadeBy;

use super::models::ReadSpaces;
use super::stored::StoredRow;
use crate::assistant::is_open;
use crate::codec::decode;
use crate::inspect::is_unreadable;
use crate::tree::part;
use crate::{Db, DbError};

/// How many pages are looked at by one statement.
const PART: i64 = 500;
/// And how much of what is stored of them, in bytes: a model can give ten times as many numbers as another one. One page alone
/// can be more.
pub(super) const PART_BYTES: i64 = 4 << 20;

/// Parts of these pages with no more than [`PART_BYTES`] of what is stored, or one page alone.
fn by_size(sizes: &[(PageId, i64)]) -> Vec<Vec<PageId>> {
    let mut parts: Vec<Vec<PageId>> = Vec::new();
    let mut left = 0;
    for (page, bytes) in sizes {
        match parts.last_mut().filter(|_| *bytes <= left) {
            Some(part) => part.push(*page),
            None => {
                parts.push(vec![*page]);
                left = PART_BYTES;
            }
        }
        left -= bytes;
    }
    parts
}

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
        reader: (MadeBy, ReadSpaces),
        limit: usize,
    ) -> Result<Vec<PageId>, DbError> {
        match self.unread_at_once(workspace, reader, limit).await {
            Err(error) if is_unreadable(&error) => {
                self.unread_part_by_part(workspace, reader, limit).await
            }
            unread => unread,
        }
    }

    /// How many pages of this server this model has read as they are now, and how many there are for it.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn pages_with_meaning(
        &self,
        (made_by, spaces): (MadeBy, ReadSpaces),
    ) -> Result<(u64, u64), DbError> {
        let (read, all): (i64, i64) = sqlx::query_as(concat!(
            "SELECT count(*) FILTER (WHERE m.search_version = p.search_version), count(*) FROM pages p
               JOIN workspaces w ON w.id = p.workspace_id AND w.deleted_at IS NULL
               JOIN spaces s ON s.workspace_id = p.workspace_id AND s.id = p.space_id
               LEFT JOIN page_meaning m
                 ON m.workspace_id = p.workspace_id AND m.page_id = p.id AND m.made_by = $1
              WHERE p.trashed_at IS NULL AND ($2 OR ",
            is_open!("s"),
            ")"
        ))
        .bind(&made_by.to_stored()[..])
        .bind(spaces.are_all())
        .fetch_one(&self.pool)
        .await?;
        Ok((decode(read)?, decode(all)?))
    }

    /// How many pages there are for a model of somebody else in the workspace that has the most of them: so many one search can have
    /// to compare.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn most_pages_for_a_model(&self) -> Result<usize, DbError> {
        let most: i64 = sqlx::query_scalar(concat!(
            "SELECT coalesce(max(pages), 0) FROM (
               SELECT count(*) AS pages FROM pages p
                 JOIN workspaces w ON w.id = p.workspace_id AND w.deleted_at IS NULL
                 JOIN spaces s ON s.workspace_id = p.workspace_id AND s.id = p.space_id
                WHERE p.trashed_at IS NULL AND ",
            is_open!("s"),
            " GROUP BY p.workspace_id) each"
        ))
        .fetch_one(&self.pool)
        .await?;
        decode(most)
    }

    async fn unread_at_once(
        &self,
        workspace: WorkspaceId,
        (made_by, spaces): (MadeBy, ReadSpaces),
        limit: usize,
    ) -> Result<Vec<PageId>, DbError> {
        let pages: Vec<Uuid> = sqlx::query_scalar(concat!(
            "SELECT p.id FROM pages p
               JOIN spaces s ON s.workspace_id = $1 AND s.id = p.space_id
               LEFT JOIN page_meaning m ON m.workspace_id = $1 AND m.page_id = p.id AND m.made_by = $2
              WHERE p.workspace_id = (SELECT id FROM workspaces WHERE id = $1 AND deleted_at IS NULL)
                AND p.trashed_at IS NULL
                AND (m.page_id IS NULL OR m.search_version <> p.search_version)
                AND ($4 OR ",
            is_open!("s"),
            ") ORDER BY p.updated_at DESC, p.id DESC LIMIT $3"
        ))
        .bind(workspace.0)
        .bind(&made_by.to_stored()[..])
        .bind(i64::try_from(limit).unwrap_or(i64::MAX))
        .bind(spaces.are_all())
        .fetch_all(&self.pool)
        .await?;
        Ok(pages.into_iter().map(PageId).collect())
    }

    async fn unread_part_by_part(
        &self,
        workspace: WorkspaceId,
        (made_by, spaces): (MadeBy, ReadSpaces),
        limit: usize,
    ) -> Result<Vec<PageId>, DbError> {
        let live: Vec<Uuid> = sqlx::query_scalar(concat!(
            "SELECT p.id FROM pages p JOIN spaces s ON s.workspace_id = $1 AND s.id = p.space_id
              WHERE p.workspace_id = (SELECT id FROM workspaces WHERE id = $1 AND deleted_at IS NULL)
                AND p.trashed_at IS NULL AND ($2 OR ",
            is_open!("s"),
            ") ORDER BY p.updated_at DESC, p.id DESC"
        ))
        .bind(workspace.0)
        .bind(spaces.are_all())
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
                 SELECT search_version FROM page_meaning
                  WHERE workspace_id = $1 AND page_id = asked.id AND made_by = $3 OFFSET 0) m ON TRUE
              WHERE m.search_version IS DISTINCT FROM p.search_version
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
        let sizes = self.sizes_of(workspace, &pages, &mut damaged).await?;
        for pages in by_size(&sizes) {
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
        }
        // It can have the numbers of two models.
        damaged.sort_unstable_by_key(|page| page.0);
        damaged.dedup();
        Ok(Some((*last, damaged)))
    }

    /// How much is stored of each of these pages, in bytes. Postgres knows that without reading it, but for a page whose row
    /// it cannot read: that one is damaged.
    async fn sizes_of(
        &self,
        workspace: WorkspaceId,
        pages: &[PageId],
        damaged: &mut Vec<PageId>,
    ) -> Result<Vec<(PageId, i64)>, DbError> {
        let mut sizes = Vec::new();
        let mut halves = Halves::of(pages);
        while let Some(pages) = halves.next() {
            let told = sqlx::query_as(
                "SELECT asked.id, m.bytes FROM unnest($2::uuid[]) AS asked (id)
                  CROSS JOIN LATERAL (
                    SELECT sum(octet_length(of_text) + octet_length(of_comments))::bigint AS bytes FROM page_meaning
                     WHERE workspace_id = $1 AND page_id = asked.id) m
                  WHERE m.bytes IS NOT NULL",
            )
            .bind(workspace.0)
            .bind(crate::codec::uuids(pages));
            let told: Result<Vec<(Uuid, i64)>, _> = told.fetch_all(&self.pool).await;
            match halves.judge(pages, told.map_err(DbError::from))? {
                Some(Asked::Told(told)) => {
                    sizes.extend(told.into_iter().map(|(page, bytes)| (PageId(page), bytes)));
                }
                Some(Asked::Unreadable(page)) => damaged.push(page),
                None => {}
            }
        }
        Ok(sizes)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_part_is_more_than_fits_into_the_memory() {
        let page = |number: u128| PageId(Uuid::from_u128(number));
        let (large, small) = (PART_BYTES / 2, 10);
        let sizes = [large, large, small, PART_BYTES * 3, small, small];
        let sizes: Vec<_> = (0..).map(page).zip(sizes).collect();
        let parts = by_size(&sizes);
        let counts: Vec<usize> = parts.iter().map(Vec::len).collect();
        assert_eq!(counts, [2, 1, 1, 2]);
        assert_eq!(parts.concat().len(), sizes.len());
        // As many pages as one statement asks for, each as large as a page with the most numbers can be.
        let most = (0..500).map(|number| (page(number), 64 * 4_112));
        for part in by_size(&most.collect::<Vec<_>>()) {
            assert!(part.len() * 64 * 4_112 <= 4 << 20);
        }
    }
}
