//! Looking at everything that is stored of databases: whether each has a view, and whether each view can be read. What a value
//! is, the constraints of its table hold.

use sqlx::types::Uuid;
use zettel_api::{PageId, ViewId};

use super::read::read_setup;
use crate::inspect::{Walk, Way};
use crate::{Db, DbError};

/// A view that nobody can open, or a database without one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DamagedDatabase {
    /// The page of the database.
    pub page: PageId,
    /// `None`: it has no view.
    pub view: Option<ViewId>,
}

/// A part of the databases of all workspaces, or of one.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InspectedDatabases {
    pub looked_at: u64,
    pub damaged: Vec<DamagedDatabase>,
}

impl Db {
    /// Looks at the next databases, `most` of them, with all of their views. `None` after the last one. It changes nothing. Of a
    /// table that has blocks which cannot be read, that is known already.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn inspect_databases(
        &self,
        walk: &mut Walk,
        most: u32,
    ) -> Result<Option<InspectedDatabases>, DbError> {
        match walk.way {
            Way::ByKey => {}
            Way::ByBlock { .. } => return Ok(None),
        }
        let rows: Vec<(Uuid, Uuid, Option<Uuid>, Option<String>)> = sqlx::query_as(
            "SELECT d.workspace_id, d.page_id, v.id, v.setup::text
               FROM (SELECT workspace_id, page_id FROM databases
                      WHERE (workspace_id, page_id) > ($1, $2) AND workspace_id <= $3
                      ORDER BY workspace_id, page_id LIMIT $4) d
               LEFT JOIN database_views v ON v.workspace_id = d.workspace_id AND v.database_id = d.page_id
              ORDER BY d.workspace_id, d.page_id",
        )
        .bind(walk.after.0)
        .bind(walk.after.1)
        .bind(walk.last_workspace)
        .bind(i64::from(most))
        .fetch_all(&self.pool)
        .await?;
        let Some((workspace, page, ..)) = rows.last() else {
            return Ok(None);
        };
        walk.after = (*workspace, *page);
        let mut found = InspectedDatabases::default();
        let mut last = None;
        for (_, page, view, setup) in &rows {
            if last.replace(page) != Some(page) {
                found.looked_at += 1;
            }
            let is_fine = setup
                .as_deref()
                .is_some_and(|setup| read_setup(setup).is_ok());
            if !is_fine {
                found.damaged.push(DamagedDatabase {
                    page: PageId(*page),
                    view: view.map(ViewId),
                });
            }
        }
        Ok(Some(found))
    }
}
