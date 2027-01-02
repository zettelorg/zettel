//! Whether what is stored can be read.

use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::PageId;

use super::stored::StoredRow;
use super::walk::PART_BYTES;
use crate::inspect::Walk;
use crate::{Db, DbError};

/// Some of what is stored.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InspectedMeanings {
    pub looked_at: u64,
    pub damaged: Vec<PageId>,
}

#[derive(FromRow)]
struct Row {
    workspace_id: Uuid,
    page_id: Uuid,
    #[sqlx(flatten)]
    stored: StoredRow,
}

impl Db {
    /// The next pages on this way, about `limit` of them, or fewer if there is much of each. A page has one row for each model that has
    /// read it. `None` at the end of the way. For `zettel verify`, whoever may read them.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn inspect_meanings(
        &self,
        walk: &mut Walk,
        limit: u32,
    ) -> Result<Option<InspectedMeanings>, DbError> {
        let rows: Vec<Row> = sqlx::query_as(
            // How long something is says its row, so nothing else is read of the pages that are for the next time. All rows of a
            // page have the same sum and the same rank.
            "SELECT workspace_id, page_id, made_by, of_text, of_comments
               FROM (SELECT part.*, rank() OVER way AS place,
                            sum(octet_length(of_text) + octet_length(of_comments)) OVER way AS bytes
                       FROM (SELECT workspace_id, page_id, made_by, of_text, of_comments FROM page_meaning
                              WHERE (workspace_id, page_id) > ($1, $2) AND workspace_id <= $3
                              ORDER BY workspace_id, page_id FETCH FIRST $4 ROWS WITH TIES) AS part
                     WINDOW way AS (ORDER BY workspace_id, page_id)) AS part
              WHERE place = 1 OR bytes <= $5
              ORDER BY workspace_id, page_id",
        )
        .bind(walk.after.0)
        .bind(walk.after.1)
        .bind(walk.last_workspace)
        .bind(i64::from(limit))
        .bind(PART_BYTES)
        .fetch_all(&self.pool)
        .await?;
        let Some(last) = rows.last() else {
            return Ok(None);
        };
        walk.after = (last.workspace_id, last.page_id);
        let damaged = rows.iter().filter(|row| row.stored.inspect().is_err());
        let mut damaged: Vec<PageId> = damaged.map(|row| PageId(row.page_id)).collect();
        damaged.dedup();
        let looked_at = rows.chunk_by(|a, b| a.page_id == b.page_id).count();
        Ok(Some(InspectedMeanings {
            looked_at: looked_at as u64,
            damaged,
        }))
    }
}
