//! Whether what is stored can be read.

use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::PageId;

use super::stored::StoredRow;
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
    /// The next pages on this way, up to `limit` of them. `None` at the end of the way. For `zettel verify`, whoever may
    /// read them.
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
            "SELECT workspace_id, page_id, made_by, of_text, of_comments FROM page_meaning
              WHERE (workspace_id, page_id) > ($1, $2) AND workspace_id <= $3
              ORDER BY workspace_id, page_id LIMIT $4",
        )
        .bind(walk.after.0)
        .bind(walk.after.1)
        .bind(walk.last_workspace)
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await?;
        let Some(last) = rows.last() else {
            return Ok(None);
        };
        walk.after = (last.workspace_id, last.page_id);
        let damaged = rows.iter().filter(|row| row.stored.inspect().is_err());
        Ok(Some(InspectedMeanings {
            looked_at: rows.len() as u64,
            damaged: damaged.map(|row| PageId(row.page_id)).collect(),
        }))
    }
}
