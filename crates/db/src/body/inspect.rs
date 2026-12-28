//! Whether the text of a page is there, for whoever looks through all of them.

use uuid::Uuid;
use zettel_api::{PageId, WorkspaceId};
use zettel_collab::StoredBody;

use super::column::in_time;
use super::open::Found;
use super::{BodyRef, Damage};
use crate::inspect::{Walk, Way, count_blocks, in_block};
use crate::{Db, DbError};

/// What is stored of the text of a page.
#[derive(Debug, Clone)]
pub enum Inspected {
    /// Nobody has edited it yet.
    Empty,
    /// Nothing of it is missing. Whether the engine can read it, the caller finds out.
    Whole {
        content: StoredBody,
        follow_up: FollowUp,
    },
    Damaged(Damage),
    /// It was deleted for good.
    Gone,
}

/// What a server makes of a page after it was edited: its text for search, and what has to go back on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FollowUp {
    Done,
    /// The server does it soon, or when it starts.
    Waits,
}

fn body((workspace, page): (Uuid, Uuid)) -> BodyRef {
    BodyRef {
        workspace: WorkspaceId(workspace),
        page: PageId(page),
    }
}

impl Db {
    /// The next pages on this way, up to `limit` of them, or those of one block. `None` at its end.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn next_bodies(
        &self,
        walk: &mut Walk,
        limit: u32,
    ) -> Result<Option<Vec<BodyRef>>, DbError> {
        if let Way::ByBlock { .. } = walk.way {
            let rows = concat!(
                "SELECT workspace_id, id FROM pages WHERE ",
                in_block!("ctid"),
                " AND workspace_id BETWEEN $2 AND $3"
            );
            return self
                .bodies_in_block(walk, count_blocks!("pages"), rows)
                .await;
        }
        let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT workspace_id, id FROM pages
              WHERE (workspace_id, id) > ($1, $2) AND workspace_id <= $3
              ORDER BY workspace_id, id LIMIT $4",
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
        walk.after = *last;
        Ok(Some(rows.into_iter().map(body).collect()))
    }

    /// The pages of which there is a document, a block of those at a time. Some of them may be pages that cannot be
    /// read themselves any more.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn next_documents(&self, walk: &mut Walk) -> Result<Option<Vec<BodyRef>>, DbError> {
        let rows = concat!(
            "SELECT workspace_id, page_id FROM page_doc WHERE ",
            in_block!("ctid"),
            " AND workspace_id BETWEEN $2 AND $3"
        );
        self.bodies_in_block(walk, count_blocks!("page_doc"), rows)
            .await
    }

    async fn bodies_in_block(
        &self,
        walk: &mut Walk,
        count: &'static str,
        rows: &'static str,
    ) -> Result<Option<Vec<BodyRef>>, DbError> {
        let Some(block) = walk.next_block(self, count).await? else {
            return Ok(None);
        };
        let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(rows)
            .bind(block)
            .bind(walk.after.0)
            .bind(walk.last_workspace)
            .fetch_all(&self.pool)
            .await?;
        Ok(Some(rows.into_iter().map(body).collect()))
    }

    /// Reads the text of a page and says what is wrong with it. Unlike [`Db::open_body`] it stores nothing.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn inspect_body(&self, body: &BodyRef) -> Result<Inspected, DbError> {
        in_time(async {
            let damage = match self.find_body(body).await? {
                Found::Whole(whole) => {
                    let is_done =
                        whole.settled.projected == whole.read.last.seq && whole.notes.is_empty();
                    return Ok(Inspected::Whole {
                        content: whole.read.content,
                        follow_up: if is_done {
                            FollowUp::Done
                        } else {
                            FollowUp::Waits
                        },
                    });
                }
                Found::Nothing => None,
                Found::Known(damaged) | Found::New(damaged) => Some(damaged.damage),
            };
            // Last, so that a page which goes meanwhile is not taken for a damaged one.
            Ok(match damage {
                _ if !self.is_kept(body).await? => Inspected::Gone,
                Some(damage) => Inspected::Damaged(damage),
                None => Inspected::Empty,
            })
        })
        .await
    }

    /// Whether a page is there to stay. What was deleted and has very many rows is only marked at first, and then
    /// goes in parts: half of such a page is no damage. [`Db::inspect_body`] has asked this already. Whoever finds
    /// damage later asks again.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn is_kept(&self, body: &BodyRef) -> Result<bool, DbError> {
        self.page_is_kept(body.workspace, body.page).await
    }

    /// The same for whoever looks at something else that a page has.
    pub(crate) async fn page_is_kept(
        &self,
        workspace: WorkspaceId,
        page: PageId,
    ) -> Result<bool, DbError> {
        // By itself: for a join Postgres looks up the least and the greatest value of a column while it plans, and
        // would then fail for every page if the block with one of those cannot be read.
        let list: Option<Uuid> = sqlx::query_scalar(
            "SELECT access_list_id FROM pages WHERE workspace_id = $1 AND id = $2",
        )
        .bind(workspace.0)
        .bind(page.0)
        .fetch_optional(&self.pool)
        .await?;
        let Some(list) = list else {
            return Ok(false);
        };
        let kept = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM workspaces WHERE id = $1 AND deleted_at IS NULL)
                AND EXISTS (SELECT 1 FROM access_lists
                             WHERE workspace_id = $1 AND id = $2 AND deleted_at IS NULL)",
        );
        let kept = kept.bind(workspace.0).bind(list);
        Ok(kept.fetch_one(&self.pool).await?)
    }
}
