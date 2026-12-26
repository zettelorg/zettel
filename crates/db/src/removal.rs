//! Removing what was deleted: a workspace, or a page with thousands of others below it.
//!
//! That can be millions of rows. So whoever deletes it only marks it, in one short transaction from which on
//! nobody finds it any more, and the rows go here. Each step is a small transaction of its own that locks
//! nothing but rows that nobody uses, and after each there is a pause as long as the step took: the disk is
//! there for the others as well. It can be stopped at any time, and goes on where it was, because what is left
//! is all that it looks at.
//!
//! - A deleted **workspace** has `workspaces.deleted_at` and no members.
//! - Deleted **pages** have an access list with `access_lists.deleted_at`, that nobody is on.

use std::time::{Duration, Instant};

use sqlx::PgConnection;
use uuid::Uuid;

use crate::{Db, DbError};

/// How many pages go in one step at most. What is on them goes along.
const PAGES: i64 = 200;

/// How many other rows go in one step.
const ROWS: i64 = 2000;

/// The longest pause between two steps.
const LONGEST_PAUSE: Duration = Duration::from_secs(1);

/// Something to remove.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Deleted {
    Workspace(Uuid),
    /// All pages with this access list.
    Pages {
        workspace: Uuid,
        list: Uuid,
    },
}

/// Some pages that have none below them any more: a page has to go after those, because they refer to it. The
/// newest first, which are mostly the ones at the bottom.
macro_rules! lowest_pages {
    ($which:literal) => {
        concat!(
            "SELECT p.id FROM pages p WHERE p.workspace_id = $1 AND ",
            $which,
            " AND NOT EXISTS (SELECT 1 FROM pages c WHERE c.workspace_id = $1 AND c.parent_id = p.id)
              ORDER BY p.id DESC LIMIT $3"
        )
    };
}

/// Deletes up to `$2` rows of a workspace, of those that `$which` chooses.
macro_rules! some_of {
    ($table:literal, $which:literal) => {
        concat!(
            "DELETE FROM ",
            $table,
            " WHERE ctid = ANY(ARRAY(SELECT ctid FROM ",
            $table,
            " WHERE workspace_id = $1",
            $which,
            " LIMIT $2))"
        )
    };
}

/// What a single page can have very much of. Everything else goes with its page.
const OF_PAGES: [&str; 3] = [
    some_of!("page_doc_update", " AND page_id = ANY($3)"),
    some_of!("page_doc_client", " AND page_id = ANY($3)"),
    some_of!("page_revision", " AND page_id = ANY($3)"),
];

/// What a workspace can have very much of besides its pages, in an order in which nothing refers to what is
/// gone. Everything else goes with its row.
const OF_WORKSPACE: [&str; 4] = [
    some_of!("import_items", ""),
    some_of!("imports", ""),
    some_of!("blobs", ""),
    some_of!("audit_log", ""),
];

impl Deleted {
    /// What was deleted first, if there is anything.
    async fn next(db: &Db) -> Result<Option<Self>, DbError> {
        let found: Option<(Uuid, Option<Uuid>)> = sqlx::query_as(
            "SELECT workspace_id, list FROM (
               SELECT id AS workspace_id, NULL::uuid AS list, deleted_at FROM workspaces WHERE deleted_at IS NOT NULL
               UNION ALL
               SELECT workspace_id, id, deleted_at FROM access_lists WHERE deleted_at IS NOT NULL
             ) AS deleted ORDER BY list IS NOT NULL, deleted_at LIMIT 1",
        )
        .fetch_optional(&db.pool)
        .await?;
        Ok(found.map(|(workspace, list)| match list {
            None => Self::Workspace(workspace),
            Some(list) => Self::Pages { workspace, list },
        }))
    }

    /// Removes some of it. `false` when nothing is left.
    async fn step(self, db: &Db) -> Result<bool, DbError> {
        let mut tx = db.pool.begin().await?;
        let conn = &mut *tx;
        let is_more = match self {
            Self::Pages { workspace, list } => {
                let lowest = lowest_pages!("p.access_list_id = $2");
                remove_pages(conn, lowest, (workspace, Some(list))).await?
            }
            Self::Workspace(id) => {
                let lowest = lowest_pages!("$2::uuid IS NULL");
                remove_pages(conn, lowest, (id, None)).await? || remove_rest(conn, id).await?
            }
        };
        tx.commit().await?;
        Ok(is_more)
    }
}

/// `false` if there are none.
async fn remove_pages(
    conn: &mut PgConnection,
    lowest: &'static str,
    (workspace, list): (Uuid, Option<Uuid>),
) -> Result<bool, DbError> {
    let pages: Vec<Uuid> = sqlx::query_scalar(lowest)
        .bind(workspace)
        .bind(list)
        .bind(PAGES)
        .fetch_all(&mut *conn)
        .await?;
    if pages.is_empty() {
        return Ok(false);
    }
    for some in OF_PAGES {
        let some = sqlx::query(some).bind(workspace).bind(ROWS).bind(&pages);
        if is_full(some.execute(&mut *conn).await?.rows_affected()) {
            return Ok(true);
        }
    }
    sqlx::query("DELETE FROM pages WHERE workspace_id = $1 AND id = ANY($2)")
        .bind(workspace)
        .bind(&pages)
        .execute(conn)
        .await?;
    Ok(true)
}

/// Once all pages are gone. `false` when the workspace is gone too.
async fn remove_rest(conn: &mut PgConnection, workspace: Uuid) -> Result<bool, DbError> {
    for some in OF_WORKSPACE {
        let some = sqlx::query(some).bind(workspace).bind(ROWS);
        if is_full(some.execute(&mut *conn).await?.rows_affected()) {
            return Ok(true);
        }
    }
    sqlx::query("DELETE FROM workspaces WHERE id = $1 AND deleted_at IS NOT NULL")
        .bind(workspace)
        .execute(conn)
        .await?;
    Ok(false)
}

fn is_full(removed: u64) -> bool {
    removed >= ROWS.unsigned_abs()
}

impl Db {
    /// Removes the rows of everything that was deleted, and returns how many workspaces and trees of pages it
    /// were. It can be stopped at any time, and done again.
    ///
    /// # Errors
    ///
    /// Fails if a query does. What is left then goes the next time.
    pub async fn remove_deleted(&self) -> Result<u64, DbError> {
        let mut removed = 0;
        while let Some(deleted) = Deleted::next(self).await? {
            loop {
                let began = Instant::now();
                if !deleted.step(self).await? {
                    break;
                }
                tokio::time::sleep(began.elapsed().min(LONGEST_PAUSE)).await;
            }
            removed += 1;
        }
        Ok(removed)
    }
}
