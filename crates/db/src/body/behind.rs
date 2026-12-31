//! What a server that stopped has left undone.

use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{PageId, WorkspaceId};

use super::BodyRef;
use super::projection::PROJECTOR_VERSION;
use crate::steps::in_time;
use crate::tree::part;
use crate::{Db, DbError};

/// A page that something has to be done for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Behind {
    pub body: BodyRef,
    pub needs: Needs,
}

/// What is missing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Needs {
    /// The projection is not of the last entry, or by another version.
    Settling,
    /// Text that was deleted unseen has to go back on the page, which takes a room. That one settles too.
    Room,
}

#[derive(FromRow)]
struct BehindRow {
    workspace_id: Uuid,
    page_id: Uuid,
    has_notes: bool,
}

impl Db {
    /// Pages that are not settled, by their ids after `after`, up to `limit` of them. Not those that are
    /// damaged.
    ///
    /// It looks at every page each time, 20,000 in 50 ms. So ask for some hundreds at once, however few are
    /// settled at the same time.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn bodies_behind(
        &self,
        after: Option<PageId>,
        limit: u32,
    ) -> Result<Vec<Behind>, DbError> {
        in_time(async {
            let rows: Vec<BehindRow> = sqlx::query_as(
                "SELECT workspace_id, page_id, has_notes FROM (
                    SELECT d.workspace_id, d.page_id,
                           EXISTS (SELECT 1 FROM page_doc_unseen n
                                    WHERE n.workspace_id = d.workspace_id AND n.page_id = d.page_id
                                      AND n.generation = d.generation) AS has_notes,
                           p.generation IS NOT DISTINCT FROM d.generation
                           AND p.projector_version IS NOT DISTINCT FROM $3
                           AND p.seq IS NOT DISTINCT FROM GREATEST(d.snapshot_seq, (
                               SELECT max(u.seq) FROM page_doc_update u
                                WHERE u.workspace_id = d.workspace_id AND u.page_id = d.page_id
                                  AND u.generation = d.generation)) AS is_projected
                      FROM page_doc d
                      LEFT JOIN page_projection p
                             ON p.workspace_id = d.workspace_id AND p.page_id = d.page_id
                     WHERE d.damage IS NULL
                       AND EXISTS (SELECT 1 FROM pages g
                                     JOIN workspaces w ON w.id = g.workspace_id AND w.deleted_at IS NULL
                                     JOIN access_lists l ON l.workspace_id = g.workspace_id
                                                        AND l.id = g.access_list_id AND l.deleted_at IS NULL
                                    WHERE g.workspace_id = d.workspace_id AND g.id = d.page_id)
                       AND d.page_id > $1) AS page
                  WHERE has_notes OR NOT is_projected
                  ORDER BY page_id LIMIT $2",
            )
            .bind(part::after(after.map(|page| page.0)))
            .bind(i64::from(limit))
            .bind(PROJECTOR_VERSION)
            .fetch_all(&self.pool)
            .await?;
            Ok(rows.into_iter().map(BehindRow::decode).collect())
        })
        .await
    }
}

impl BehindRow {
    fn decode(self) -> Behind {
        Behind {
            body: BodyRef {
                workspace: WorkspaceId(self.workspace_id),
                page: PageId(self.page_id),
            },
            needs: if self.has_notes {
                Needs::Room
            } else {
                Needs::Settling
            },
        }
    }
}
