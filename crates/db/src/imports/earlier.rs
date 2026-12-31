//! What earlier imports have made, for the links of a later one.

use futures_util::TryStreamExt as _;
use uuid::Uuid;
use zettel_api::{AccessLevel, PageId};

use super::ImportJob;
use crate::access::{as_person, readable_cte};
use crate::{Db, DbError};

/// How many pages are looked at, the newest first. That is several times what one export may have.
const MOST: i64 = 300_000;

/// The pages of the notes that earlier imports have made and that `$2` can open, from the newest one that has made each.
/// Those are left out that this import has itself, and those with an id that every Trilium has or that is a path: it says
/// nothing about which note it is.
const EARLIER: &str = concat!(
    readable_cte!(),
    ", made AS (
       SELECT n.source_id, n.page_id, n.import_id FROM imports i
         JOIN import_items n ON n.workspace_id = i.workspace_id AND n.import_id = i.id
        WHERE i.workspace_id = $1 AND i.id <> $5 AND n.state IN ('imported', 'failed')
          AND n.source_id !~ '^(root$|_|/)'
        ORDER BY n.import_id DESC LIMIT $6
     ) SELECT DISTINCT ON (made.source_id) made.source_id, made.page_id
         FROM made JOIN pages p ON p.workspace_id = $1 AND p.id = made.page_id AND p.trashed_at IS NULL
        WHERE p.access_list_id IN (SELECT id FROM readable)
          AND NOT EXISTS (SELECT 1 FROM import_items own
                           WHERE own.source_id = made.source_id AND own.workspace_id = $1 AND own.import_id = $5
                             AND own.state <> 'skipped' AND own.state <> 'clone')
        ORDER BY made.source_id, made.import_id DESC"
);

impl Db {
    /// The notes that somebody has imported before in the same workspace, each by its id in the program that it comes
    /// from, with its page. A collection can come in several exports, and links lead from one to the other. Only pages that
    /// whoever has uploaded this can open now, and that are not in the trash.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn earlier_pages(&self, job: &ImportJob) -> Result<Vec<(String, PageId)>, DbError> {
        let Some(creator) = job.creator else {
            return Ok(Vec::new());
        };
        let rows = as_person::<(String, Uuid)>(EARLIER, job.workspace, creator, AccessLevel::Full)
            .bind(job.import.0)
            .bind(MOST)
            .fetch(&self.pool);
        let pages = rows.map_ok(|(note, page)| (note, PageId(page)));
        Ok(pages.try_collect().await?)
    }
}
