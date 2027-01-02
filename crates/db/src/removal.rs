//! Removing what was deleted: a workspace, or a page with thousands of others below it.
//!
//! That can be millions of rows. So whoever deletes it only marks it, in one short transaction from which on
//! nobody finds it any more, and the rows go here. Each step is a small transaction of its own that locks
//! nothing but rows that nobody uses, and after each there is a pause as long as the step took: the disk is
//! there for the others as well. It can be stopped at any time, and goes on where it was, because what is left
//! is all that it looks at.
//!
//! One that cannot be removed is left alone for a while, and the others go meanwhile. If a step takes too long,
//! the next one is smaller: see `patience.rs`.
//!
//! - A deleted **workspace** has `workspaces.deleted_at` and no members.
//! - A **private space** of a deleted account has `spaces.goes_at`. Of what is in the trash there, the pages go that nobody
//!   can open.
//! - Deleted **pages** have an access list with `access_lists.deleted_at`, that nobody is on.

mod patience;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use sqlx::PgConnection;
use uuid::Uuid;

use crate::steps::statement;
use crate::{Db, DbError};
use patience::{FIRST_PAUSE, Size, Waiting};

/// The longest pause between two steps.
const LONGEST_PAUSE: Duration = Duration::from_secs(1);

/// Something to remove.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Deleted {
    Workspace(Uuid),
    /// All pages with this access list.
    Pages {
        workspace: Uuid,
        list: Uuid,
    },
    /// What a deleted account left in the trash of its private space.
    Private {
        workspace: Uuid,
        space: Uuid,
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

/// The pages of the space `$2` that are in the trash, and that nobody can open any more.
const NOBODYS_PAGES: &str = lowest_pages!(
    "p.space_id = $2 AND p.trashed_at IS NOT NULL AND p.access_list_id NOT IN (
       WITH RECURSIVE open AS (
         SELECT l.id FROM access_lists l
          WHERE l.workspace_id = $1 AND l.space_id = $2
            AND EXISTS (SELECT 1 FROM access_grants g WHERE g.workspace_id = $1 AND g.access_list_id = l.id)
         UNION
         SELECT l.id FROM open o JOIN access_lists l ON l.workspace_id = $1 AND l.inherits_from = o.id
       ) SELECT id FROM open)"
);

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

/// What is on a page and can be much, in an order in which nothing refers to what is gone. Each version, snapshot
/// or projection can have many megabytes, and a page can have two thousand threads of a hundred comments, so
/// they do not have to go in one statement with their page. Everything else goes with it.
const OF_PAGES: [&str; 12] = [
    some_of!("notifications", " AND page_id = ANY($3)"),
    some_of!("comments", " AND page_id = ANY($3)"),
    some_of!("comment_threads", " AND page_id = ANY($3)"),
    some_of!("page_mentions", " AND page_id = ANY($3)"),
    some_of!("page_doc_update", " AND page_id = ANY($3)"),
    some_of!("page_doc_client", " AND page_id = ANY($3)"),
    some_of!("page_doc_unseen", " AND page_id = ANY($3)"),
    some_of!("page_doc_damaged", " AND page_id = ANY($3)"),
    some_of!("page_revision", " AND page_id = ANY($3)"),
    some_of!("page_projection", " AND page_id = ANY($3)"),
    some_of!("page_meaning", " AND page_id = ANY($3)"),
    some_of!("page_doc", " AND page_id = ANY($3)"),
];

/// What a workspace can have very much of besides its pages, in an order in which nothing refers to what is
/// gone. Everything else goes with its row.
const OF_WORKSPACE: [&str; 4] = [
    some_of!("import_items", ""),
    some_of!("imports", ""),
    some_of!("blobs", ""),
    // What happened inside a workspace goes with it: whoever deletes it expects that its data is gone. That it
    // was deleted stays for good, as a line in the server's log (`InstanceAudit::WorkspaceDeleted`), which was
    // written in the transaction that deleted it.
    some_of!("audit_log", ""),
];

impl Deleted {
    /// Everything that is left to remove, what was deleted first at the beginning, and workspaces before pages.
    async fn all(db: &Db) -> Result<Vec<Self>, DbError> {
        let found = sqlx::query_as(
            "SELECT workspace_id, list, space FROM (
               SELECT id AS workspace_id, NULL::uuid AS list, NULL::uuid AS space, deleted_at
                 FROM workspaces WHERE deleted_at IS NOT NULL
               UNION ALL
               SELECT workspace_id, id, NULL, deleted_at FROM access_lists WHERE deleted_at IS NOT NULL
               UNION ALL
               SELECT workspace_id, NULL, id, goes_at FROM spaces WHERE goes_at <= now()
             ) AS deleted ORDER BY list IS NOT NULL OR space IS NOT NULL, deleted_at",
        );
        let found: Vec<(Uuid, Option<Uuid>, Option<Uuid>)> =
            statement(found.fetch_all(&db.pool)).await?;
        let deleted = found
            .into_iter()
            .map(|(workspace, list, space)| match (list, space) {
                (None, None) => Self::Workspace(workspace),
                (Some(list), _) => Self::Pages { workspace, list },
                (None, Some(space)) => Self::Private { workspace, space },
            });
        Ok(deleted.collect())
    }

    fn workspace(self) -> Uuid {
        match self {
            Self::Workspace(workspace)
            | Self::Pages { workspace, .. }
            | Self::Private { workspace, .. } => workspace,
        }
    }

    /// Whether it is there and was deleted. Two servers that remove the same take turns.
    async fn is_marked(self, conn: &mut PgConnection) -> Result<bool, DbError> {
        let marked = match self {
            Self::Workspace(id) => sqlx::query(
                "SELECT 1 FROM workspaces WHERE id = $1 AND deleted_at IS NOT NULL FOR UPDATE",
            )
            .bind(id),
            Self::Pages { workspace, list } => sqlx::query(
                "SELECT 1 FROM access_lists
                  WHERE workspace_id = $1 AND id = $2 AND deleted_at IS NOT NULL FOR UPDATE",
            )
            .bind(workspace)
            .bind(list),
            Self::Private { workspace, space } => sqlx::query(
                "SELECT 1 FROM spaces WHERE workspace_id = $1 AND id = $2 AND goes_at <= now() FOR UPDATE",
            )
            .bind(workspace)
            .bind(space),
        };
        Ok(statement(marked.fetch_optional(conn)).await?.is_some())
    }

    /// Removes some of it. `false` when nothing is left. Each statement has an end of its own: there are many, and a
    /// workspace that is large takes long.
    async fn step(self, db: &Db, size: Size) -> Result<bool, DbError> {
        let mut tx = statement(db.pool.begin()).await?;
        let conn = &mut *tx;
        // Nothing is ever removed that nobody has deleted, whoever calls this.
        if !self.is_marked(conn).await? {
            return Ok(false);
        }
        let is_more = match self {
            Self::Pages { workspace, list } => {
                let lowest = lowest_pages!("p.access_list_id = $2");
                remove_pages(conn, lowest, (workspace, Some(list)), size).await?
            }
            Self::Private { workspace, space } => {
                remove_pages(conn, NOBODYS_PAGES, (workspace, Some(space)), size).await?
                    || leave_space(conn, workspace, space).await?
            }
            Self::Workspace(id) => {
                let lowest = lowest_pages!("$2::uuid IS NULL");
                remove_pages(conn, lowest, (id, None), size).await?
                    || remove_rest(conn, id, size).await?
            }
        };
        statement(tx.commit()).await?;
        Ok(is_more)
    }

    /// Removes all of it, step by step. `size` is that of the last one.
    async fn remove(self, db: &Db, size: &mut Size) -> Result<(), DbError> {
        loop {
            let began = Instant::now();
            match self.step(db, *size).await {
                Ok(true) => *size = size.after(began.elapsed()),
                Ok(false) => return Ok(()),
                Err(error) if error.took_too_long() => *size = size.less().ok_or(error)?,
                Err(error) => return Err(error),
            }
            tokio::time::sleep(began.elapsed().min(LONGEST_PAUSE)).await;
        }
    }
}

/// `false` if there are none.
async fn remove_pages(
    conn: &mut PgConnection,
    lowest: &'static str,
    (workspace, which): (Uuid, Option<Uuid>),
    size: Size,
) -> Result<bool, DbError> {
    let pages = sqlx::query_scalar(lowest)
        .bind(workspace)
        .bind(which)
        .bind(size.pages());
    let pages: Vec<Uuid> = statement(pages.fetch_all(&mut *conn)).await?;
    if pages.is_empty() {
        return Ok(false);
    }
    for some in OF_PAGES {
        let some = sqlx::query(some)
            .bind(workspace)
            .bind(size.rows())
            .bind(&pages);
        if is_full(
            statement(some.execute(&mut *conn)).await?.rows_affected(),
            size,
        ) {
            return Ok(true);
        }
    }
    let empty = sqlx::query("DELETE FROM pages WHERE workspace_id = $1 AND id = ANY($2)")
        .bind(workspace)
        .bind(&pages);
    statement(empty.execute(conn)).await?;
    Ok(true)
}

/// Once nothing is left to remove of a private space: it goes as well, or stays as it is for whoever can open something in
/// it or takes it over. Always `false`.
async fn leave_space(
    conn: &mut PgConnection,
    workspace: Uuid,
    space: Uuid,
) -> Result<bool, DbError> {
    for sql in [
        "DELETE FROM spaces s WHERE s.workspace_id = $1 AND s.id = $2
            AND NOT EXISTS (SELECT 1 FROM pages p WHERE p.workspace_id = $1 AND p.space_id = $2)
            AND NOT EXISTS (SELECT 1 FROM access_lists l
                              JOIN access_grants g ON g.workspace_id = $1 AND g.access_list_id = l.id
                             WHERE l.workspace_id = $1 AND l.space_id = $2)",
        "UPDATE spaces SET goes_at = NULL WHERE workspace_id = $1 AND id = $2",
    ] {
        let sql = sqlx::query(sql).bind(workspace).bind(space);
        statement(sql.execute(&mut *conn)).await?;
    }
    Ok(false)
}

/// Once all pages are gone. `false` when the workspace is gone too.
async fn remove_rest(
    conn: &mut PgConnection,
    workspace: Uuid,
    size: Size,
) -> Result<bool, DbError> {
    for some in OF_WORKSPACE {
        let some = sqlx::query(some).bind(workspace).bind(size.rows());
        if is_full(
            statement(some.execute(&mut *conn)).await?.rows_affected(),
            size,
        ) {
            return Ok(true);
        }
    }
    let empty = sqlx::query("DELETE FROM workspaces WHERE id = $1").bind(workspace);
    statement(empty.execute(conn)).await?;
    Ok(false)
}

fn is_full(removed: u64, size: Size) -> bool {
    removed >= size.rows().unsigned_abs()
}

/// What this server could not remove so far.
#[derive(Debug, Clone)]
pub(crate) struct Removals(Arc<Mutex<Waiting<Deleted>>>);

impl Default for Removals {
    fn default() -> Self {
        Self::new(FIRST_PAUSE)
    }
}

impl Removals {
    fn new(first_pause: Duration) -> Self {
        Self(Arc::new(Mutex::new(Waiting::new(first_pause))))
    }

    /// Nothing that holds the lock can leave it half changed, so a panic does not spoil it.
    fn lock(&self) -> MutexGuard<'_, Waiting<Deleted>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What [`Db::remove_deleted`] has done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Removed {
    /// How many workspaces and trees of pages are gone.
    pub count: u64,
    /// In how long to come back for one that could not be removed. `None`: nothing is left.
    pub again: Option<Duration>,
}

impl Db {
    /// The same handle with another pause after something could not be removed the first time, for tests.
    #[must_use]
    pub fn with_first_pause(self, first_pause: Duration) -> Self {
        Self {
            removals: Removals::new(first_pause),
            ..self
        }
    }

    /// Removes the rows of everything that was deleted. It can be stopped at any time, and done again. What
    /// cannot be removed is left alone for a while, which gets longer each time, and the others go.
    ///
    /// # Errors
    ///
    /// Fails if nobody can say what was deleted.
    pub async fn remove_deleted(&self) -> Result<Removed, DbError> {
        let mut count = 0;
        loop {
            let all = Deleted::all(self).await?;
            let next = self.removals.lock().next(&all, Instant::now());
            let Some((deleted, mut size)) = next else {
                let again = self.removals.lock().again(Instant::now());
                return Ok(Removed { count, again });
            };
            match deleted.remove(self, &mut size).await {
                Ok(()) => {
                    self.removals.lock().removed(deleted);
                    count += 1;
                }
                Err(error) => {
                    let pause = self.removals.lock().failed(deleted, size, Instant::now());
                    let workspace = deleted.workspace();
                    tracing::warn!(%workspace, ?deleted, ?error, ?pause, "cannot remove what was deleted");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use anyhow::Result;
    use zettel_test_support::TestDb;
    use zettel_test_support::fixtures::{PageWorld, World};

    use super::*;

    /// Whatever goes wrong before: a step looks for the mark itself.
    #[tokio::test]
    async fn nothing_goes_that_nobody_has_deleted() -> Result<()> {
        let test_db = TestDb::new().await?;
        let world = World::create(&test_db).await?;
        let pages = PageWorld::create(&test_db, &world.a).await?;
        let db = Db::from_pool(test_db.pool().clone());
        let workspace = world.a.id.0;
        let rows = async || {
            let rows =
                "SELECT (SELECT count(*) FROM pages) || ' ' || (SELECT count(*) FROM workspaces)";
            test_db.texts(rows, &[]).await
        };
        let before = rows().await?;
        let list = pages.restricted_list.0;
        for live in [
            Deleted::Workspace(workspace),
            Deleted::Pages { workspace, list },
            Deleted::Private {
                workspace,
                space: pages.private.id.0,
            },
        ] {
            assert!(!live.step(&db, Size::default()).await?, "{live:?}");
            assert_eq!(rows().await?, before, "{live:?}");
        }
        test_db.close().await
    }
}
