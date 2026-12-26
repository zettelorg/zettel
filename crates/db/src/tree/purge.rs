//! Deleting pages for good.

use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{AccessLevel, AccessListId, PageId, Position};

use super::PageInTrash;
use super::announce::{announce_changed, announce_gone, with_lists};
use super::position::between;
use crate::access::{as_reader, readable_cte};
use crate::approval::Doomed;
use crate::codec::decode;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Scope};

/// The page `$5` and what is below it. It goes no further than a page to which the caller has no full
/// access: that one is kept, with everything below it, whoever that belongs to.
const DOOMED: &str = concat!(
    readable_cte!(),
    ", sub AS (
       SELECT $5::uuid AS id, FALSE AS is_kept
       UNION ALL
       SELECT c.id, c.access_list_id NOT IN (SELECT id FROM readable WHERE level = 40)
         FROM sub s JOIN pages c ON c.workspace_id = $1 AND c.parent_id = s.id
        WHERE NOT s.is_kept
     ) SELECT id, is_kept FROM sub"
);

/// How many pages are deleted while the caller waits. With more it would take longer than a request may, as it
/// did with 100,000.
const AT_ONCE: usize = 1000;

#[derive(FromRow)]
struct DoomedRow {
    id: Uuid,
    is_kept: bool,
}

impl PageInTrash {
    /// Deletes the page for good, with those below it to which the caller has full access. The others stay
    /// in the trash, at the top of their space. No answer tells the caller that there are any; whoever has to
    /// approve it is told that there are some.
    pub(crate) async fn delete(self, tx: &mut WorkspaceTx) -> Result<Doomed, DbError> {
        self.belongs_to(tx)?;
        let below = as_reader::<DoomedRow>(DOOMED, tx.scope()).bind(self.page_id().0);
        let below = below.fetch_all(tx.conn()).await?;
        let (kept, doomed): (Vec<_>, Vec<_>) = below.into_iter().partition(|row| row.is_kept);
        let ids = |rows: Vec<DoomedRow>| rows.into_iter().map(|row| row.id).collect::<Vec<_>>();
        let doomed = ids(doomed);
        let below = Doomed {
            // The first one is the page itself.
            gone: doomed.len().saturating_sub(1),
            keeps_some: !kept.is_empty(),
            readers: tx.look_at_readers_of(&doomed).await?,
        };
        self.detach(tx, ids(kept)).await?;
        let deleted = if doomed.len() > AT_ONCE {
            self.hide(tx, &doomed).await?
        } else {
            sqlx::query_as(
                "DELETE FROM pages WHERE workspace_id = $1 AND id = ANY($2) RETURNING id, access_list_id",
            )
            .bind(tx.scope().workspace_id().0)
            .bind(doomed)
            .fetch_all(tx.conn())
            .await?
        };
        announce_gone(tx, with_lists(deleted));
        Ok(below)
    }

    /// Deletes `doomed`, this page and what goes with it, for everybody. Their rows are left for later: see
    /// `removal.rs`.
    ///
    /// They get an access list with nobody on it, and are no longer below any other page. Whatever finds
    /// pages asks for a list that its reader is on. Returns them, each with the list it had.
    async fn hide(
        &self,
        tx: &mut WorkspaceTx,
        doomed: &[Uuid],
    ) -> Result<Vec<(Uuid, Uuid)>, DbError> {
        self.belongs_to(tx)?;
        let workspace = tx.scope().workspace_id().0;
        let end = self.at_the_end_of_the_space(tx, 1).await?.pop();
        for sql in [
            // Whoever has a link to one of the pages does not become a guest any more.
            "DELETE FROM invites WHERE workspace_id = $1 AND page_id = ANY($2)",
            "DELETE FROM access_lists WHERE workspace_id = $1 AND page_id = ANY($2)",
        ] {
            sqlx::query(sql)
                .bind(workspace)
                .bind(doomed)
                .execute(tx.conn())
                .await?;
        }
        let nobodys = AccessListId::generate();
        sqlx::query(
            "INSERT INTO access_lists (workspace_id, id, space_id, page_id, deleted_at)
             VALUES ($1, $2, $3, $4, now())",
        )
        .bind(workspace)
        .bind(nobodys.0)
        .bind(self.space_id().0)
        .bind(self.page_id().0)
        .execute(tx.conn())
        .await?;
        let hidden = sqlx::query_as(
            "UPDATE pages p
                SET access_list_id = $3, trash_root_id = $4,
                    parent_id = CASE WHEN p.id = $4 THEN NULL ELSE p.parent_id END,
                    position = CASE WHEN p.id = $4 THEN $5 ELSE p.position END
              WHERE p.workspace_id = $1 AND p.id = ANY($2)
             RETURNING p.id, old.access_list_id",
        )
        .bind(workspace)
        .bind(doomed)
        .bind(nobodys.0)
        .bind(self.page_id().0)
        .bind(end.map(String::from))
        .fetch_all(tx.conn())
        .await?;
        Ok(hidden)
    }

    /// Puts `kept`, pages below this one, at the end of the top of its space, each as something of its own
    /// in the trash.
    ///
    /// Each has a restricted list. Any other page has at least the access of the one above it, and there
    /// the caller has full access, or it would have been kept instead. So nobody gets or loses access here,
    /// and if that were ever wrong, Postgres would refuse the commit: the list would not be the nearest.
    async fn detach(&self, tx: &mut WorkspaceTx, kept: Vec<Uuid>) -> Result<(), DbError> {
        self.belongs_to(tx)?;
        if kept.is_empty() {
            return Ok(());
        }
        let positions = self.at_the_end_of_the_space(tx, kept.len()).await?;
        let positions: Vec<String> = positions.into_iter().map(String::from).collect();
        let workspace = tx.scope().workspace_id();
        let detached: Vec<(Uuid, Uuid)> = sqlx::query_as(
            "UPDATE pages p SET parent_id = NULL, position = new.position
               FROM unnest($2::uuid[], $3::text[]) AS new (id, position)
              WHERE p.workspace_id = $1 AND p.id = new.id
             RETURNING p.id, p.access_list_id",
        )
        .bind(workspace.0)
        .bind(&kept)
        .bind(positions)
        .fetch_all(tx.conn())
        .await?;
        // What went to the trash with a page that is deleted now belongs to the kept one. What somebody
        // had put there before stays what it is.
        sqlx::query(
            "WITH RECURSIVE sub AS (
               SELECT id AS top, id FROM unnest($2::uuid[]) AS id
               UNION ALL
               SELECT s.top, c.id FROM sub s
                 JOIN pages c ON c.workspace_id = $1 AND c.parent_id = s.id
             )
             UPDATE pages p SET trash_root_id = sub.top FROM sub
              WHERE p.workspace_id = $1 AND p.id = sub.id
                AND NOT EXISTS (SELECT 1 FROM sub own WHERE own.id = p.trash_root_id)",
        )
        .bind(workspace.0)
        .bind(&kept)
        .execute(tx.conn())
        .await?;
        announce_changed(tx, with_lists(detached));
        Ok(())
    }

    /// Positions for `count` pages after everything at the top of the space.
    async fn at_the_end_of_the_space(
        &self,
        tx: &mut WorkspaceTx,
        count: usize,
    ) -> Result<Vec<Position>, DbError> {
        let last: Option<String> = sqlx::query_scalar(
            "SELECT max(position) FROM pages
              WHERE workspace_id = $1 AND space_id = $2 AND parent_id IS NULL",
        )
        .bind(tx.scope().workspace_id().0)
        .bind(self.space_id().0)
        .fetch_one(tx.conn())
        .await?;
        let mut last: Option<Position> = last.map(decode).transpose()?;
        let mut positions = Vec::with_capacity(count);
        for _ in 0..count {
            let next = between(last.as_ref(), None)?;
            positions.push(next.clone());
            last = Some(next);
        }
        Ok(positions)
    }
}

impl Db {
    /// Deletes a page in the trash for good, and those below it to which the caller has full access. The
    /// others are kept in the trash, at the top of their space.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::page_in_trash`, where the caller needs `full`. Otherwise fails if a query
    /// fails.
    pub async fn delete_page(&self, scope: &Scope, page: PageId) -> Result<(), DbError> {
        let deleted = retry(|| self.delete_page_once(scope, page)).await;
        // Also if nobody knows whether it was stored.
        self.dropped.notify_one();
        deleted
    }

    async fn delete_page_once(&self, scope: &Scope, page: PageId) -> Result<(), DbError> {
        let mut tx = self.write_in(scope).await?;
        let trashed = tx.page_in_trash(page, AccessLevel::Full).await?;
        let before = tx.look_at_page(page, Some(trashed.root())).await?;
        let below = trashed.delete(&mut tx).await?;
        tx.tell_delete(before, below)?;
        tx.commit().await
    }
}
