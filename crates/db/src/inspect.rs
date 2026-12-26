//! Looking through all that is stored, to find what cannot be read any more. It changes nothing, needs no right
//! to write, and goes on beside a running server.

use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{WorkspaceId, WorkspaceSlug};

use crate::codec::decode;
use crate::{Db, DbError};

/// The way through a table with the rows of all workspaces, or of one, from each part to the next.
#[derive(Debug, Clone, Copy)]
pub struct Walk {
    /// The row that was the last of a part: its workspace and its id.
    pub(crate) after: (Uuid, Uuid),
    pub(crate) last_workspace: Uuid,
}

impl Walk {
    #[must_use]
    pub fn through_all() -> Self {
        Self {
            after: (Uuid::nil(), Uuid::nil()),
            last_workspace: Uuid::max(),
        }
    }

    #[must_use]
    pub fn through(workspace: WorkspaceId) -> Self {
        Self {
            after: (workspace.0, Uuid::nil()),
            last_workspace: workspace.0,
        }
    }
}

/// How much there is to look at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Totals {
    pub pages: u64,
    /// Those that are stored more than once count once.
    pub files: u64,
    pub file_bytes: u64,
    /// Files that are not here whole yet: on their way, or given up and not cleaned away so far.
    pub uploads: u64,
}

#[derive(FromRow)]
struct TotalsRow {
    pages: i64,
    files: i64,
    file_bytes: i64,
    uploads: i64,
}

impl Db {
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn totals(&self, walk: Walk) -> Result<Totals, DbError> {
        let row: TotalsRow = sqlx::query_as(
            "SELECT (SELECT count(*) FROM pages WHERE workspace_id BETWEEN $1 AND $2) AS pages,
                    count(*) FILTER (WHERE state <> 'uploading') AS files,
                    coalesce(sum(size_bytes) FILTER (WHERE state <> 'uploading'), 0)::bigint AS file_bytes,
                    count(*) FILTER (WHERE state = 'uploading') AS uploads
               FROM blobs WHERE workspace_id BETWEEN $1 AND $2",
        )
        .bind(walk.after.0)
        .bind(walk.last_workspace)
        .fetch_one(&self.pool)
        .await?;
        Ok(Totals {
            pages: decode(row.pages)?,
            files: decode(row.files)?,
            file_bytes: decode(row.file_bytes)?,
            uploads: decode(row.uploads)?,
        })
    }

    /// The workspace with this address, whoever asks. One that is being removed may still have the address that
    /// another one has now.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn workspace_at(&self, slug: &WorkspaceSlug) -> Result<Option<WorkspaceId>, DbError> {
        let found = sqlx::query_scalar(
            "SELECT id FROM workspaces w WHERE slug = $1
              ORDER BY to_jsonb(w) ->> 'deleted_at' NULLS FIRST LIMIT 1",
        );
        let found: Option<Uuid> = found.bind(slug.as_str()).fetch_optional(&self.pool).await?;
        Ok(found.map(WorkspaceId))
    }
}
