//! Looking through all that is stored, to find what cannot be read any more. It changes nothing, needs no right
//! to write, and goes on beside a running server.
//!
//! A disk that fails takes blocks out of tables. Whoever looks goes on without those: see [`is_unreadable`].

use std::error::Error;

use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{WorkspaceId, WorkspaceSlug};

use crate::codec::decode;
use crate::error::is_damaged_storage;
use crate::{Db, DbError};

/// The way through a table with the rows of all workspaces, or of one, from each part to the next.
#[derive(Debug, Clone, Copy)]
pub struct Walk {
    /// The row that was the last of a part: its workspace and its id.
    pub(crate) after: (Uuid, Uuid),
    pub(crate) last_workspace: Uuid,
    pub(crate) way: Way,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Way {
    /// From each key to the next one.
    ByKey,
    /// From each block of the table to the next one, whatever is in it. A row that somebody changes meanwhile may
    /// be missed or come twice, so this is only for a table that has blocks which cannot be read.
    ByBlock { next: i64, end: Option<i64> },
}

impl Walk {
    #[must_use]
    pub fn through_all() -> Self {
        Self {
            after: (Uuid::nil(), Uuid::nil()),
            last_workspace: Uuid::max(),
            way: Way::ByKey,
        }
    }

    #[must_use]
    pub fn through(workspace: WorkspaceId) -> Self {
        Self {
            after: (workspace.0, Uuid::nil()),
            last_workspace: workspace.0,
            way: Way::ByKey,
        }
    }

    /// The same through what can be read of a table that has blocks which cannot. Each of those is an error, for
    /// which [`is_unreadable`] is true. Ask on after it.
    #[must_use]
    pub fn by_block(self) -> Self {
        let way = Way::ByBlock { next: 0, end: None };
        Self { way, ..self }
    }

    /// The block to read now, and `None` after the last one. `count` asks how many there are.
    pub(crate) async fn next_block(
        &mut self,
        db: &Db,
        count: &'static str,
    ) -> Result<Option<i64>, DbError> {
        let (next, end) = match self.way {
            Way::ByKey => (0, None),
            Way::ByBlock { next, end } => (next, end),
        };
        let end = match end {
            Some(end) => end,
            None => sqlx::query_scalar(count).fetch_one(&db.pool).await?,
        };
        self.way = Way::ByBlock {
            next: next + 1,
            end: Some(end),
        };
        Ok((next < end).then_some(next))
    }
}

/// How many blocks a table has.
macro_rules! count_blocks {
    ($table:literal) => {
        concat!(
            "SELECT pg_relation_size('",
            $table,
            "') / current_setting('block_size')::bigint"
        )
    };
}
/// The rows in the block `$1`, by the column with their place, such as `ctid`.
macro_rules! in_block {
    ($place:literal) => {
        concat!(
            $place,
            " >= format('(%s,0)', $1::bigint)::tid AND ",
            $place,
            " < format('(%s,0)', $1::bigint + 1)::tid"
        )
    };
}
pub(crate) use {count_blocks, in_block};

/// Whether Postgres could not read a part of what it has stored: a block is not what was written, or the disk
/// gives an error. Everything else can still be there.
#[must_use]
pub fn is_unreadable(error: &(dyn Error + 'static)) -> bool {
    let mut cause = Some(error);
    while let Some(error) = cause {
        if error.downcast_ref().is_some_and(is_damaged_storage) {
            return true;
        }
        cause = error.source();
    }
    false
}

/// One of the tables of Zettel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    id: i64,
    pub name: String,
}

/// How much there is to look at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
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
    /// Whether anybody has an account. Nobody can use Zettel without one, so a database that has none was never
    /// used, or is not the one that was meant.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn has_accounts(&self) -> Result<bool, DbError> {
        let found = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users)");
        Ok(found.fetch_one(&self.pool).await?)
    }

    /// Every table, whichever version has made it.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn tables(&self) -> Result<Vec<Table>, DbError> {
        // The schema that the queries here find their tables in: a restore on Kubernetes looks into another one.
        let rows: Vec<(i64, String)> = sqlx::query_as(
            "SELECT oid::bigint, relname::text FROM pg_class
              WHERE relnamespace = current_schema()::regnamespace AND relkind = 'r' ORDER BY relname",
        )
        .fetch_all(&self.pool)
        .await?;
        let tables = rows.into_iter().map(|(id, name)| Table { id, name });
        Ok(tables.collect())
    }

    /// Has Postgres read every block of a table, and of what is kept beside it because it is large. Postgres
    /// compares each with its checksum when it comes from the disk. No row leaves the server.
    ///
    /// # Errors
    ///
    /// Fails if a query does. [`is_unreadable`] says whether it is because of the table.
    pub async fn read_table(&self, table: &Table) -> Result<(), DbError> {
        // A query with the name of the table in it, which Postgres takes from its own catalog. Counting `ctid`
        // needs the table itself, where any other count is happy with an index. What is kept beside it only a
        // superuser may read as a table, which the account of compose.yaml is.
        let _read: Vec<bool> = sqlx::query_scalar(
            "SELECT query_to_xml(format('SELECT count(ctid) FROM %s', part::regclass), true, true, '') IS NULL
               FROM pg_class c, unnest(ARRAY[c.oid, CASE WHEN has_schema_privilege('pg_toast', 'USAGE')
                                                         THEN nullif(c.reltoastrelid, 0) END]) AS part
              WHERE c.oid = $1::bigint::oid AND part IS NOT NULL",
        )
        .bind(table.id)
        .fetch_all(&self.pool)
        .await?;
        Ok(())
    }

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

    /// The workspace with this address, whoever asks. Not one that is being removed.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn workspace_at(&self, slug: &WorkspaceSlug) -> Result<Option<WorkspaceId>, DbError> {
        let found =
            sqlx::query_scalar("SELECT id FROM workspaces WHERE slug = $1 AND deleted_at IS NULL");
        let found: Option<Uuid> = found.bind(slug.as_str()).fetch_optional(&self.pool).await?;
        Ok(found.map(WorkspaceId))
    }
}
