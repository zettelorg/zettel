//! What a server has to fetch, and in whose name.

use sqlx::FromRow;
use time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{AccessLevel, LinkPreviewId, PageId, UserId, WebLink, WorkspaceId};

use super::{PreviewCost, PreviewOutcome};
use crate::codec::decode;
use crate::once::Unnamed;
use crate::tree::LivePage;
use crate::write::{LockedTx, WorkspaceTx};
use crate::{Db, DbError, Refusal};

/// How many times a server may begin with one. If it never gets to the end, something there may be what stops it.
/// A start that ended because the database was gone is given back (`Db::give_back_preview`), and does not count.
pub const MOST_TRIES: i16 = 3;

/// One that waits.
#[derive(Debug, Clone)]
pub struct PreviewJob {
    pub(super) workspace: WorkspaceId,
    pub(super) page: PageId,
    pub(super) id: LinkPreviewId,
    pub(super) asked_by: UserId,
    /// Of the time that is meant: somebody may ask again once it is over.
    pub(super) asked_at: OffsetDateTime,
    pub href: WebLink,
}

impl PreviewJob {
    #[must_use]
    pub fn id(&self) -> LinkPreviewId {
        self.id
    }

    #[must_use]
    pub fn workspace_id(&self) -> WorkspaceId {
        self.workspace
    }

    #[must_use]
    pub fn asked_by(&self) -> UserId {
        self.asked_by
    }
}

/// What is not to be claimed now: what this server is fetching, and for whom it is fetching enough.
#[derive(Debug, Clone, Default)]
pub struct BusyWith {
    pub previews: Vec<LinkPreviewId>,
    pub people: Vec<UserId>,
    pub workspaces: Vec<WorkspaceId>,
}

#[derive(FromRow)]
struct JobRow {
    workspace_id: Uuid,
    page_id: Uuid,
    id: Uuid,
    asked_by: Uuid,
    asked_at: OffsetDateTime,
    href: String,
    tries: i16,
}

impl JobRow {
    fn read(self) -> Result<PreviewJob, DbError> {
        Ok(PreviewJob {
            workspace: WorkspaceId(self.workspace_id),
            page: PageId(self.page_id),
            id: LinkPreviewId(self.id),
            asked_by: UserId(self.asked_by),
            asked_at: self.asked_at,
            href: decode(self.href)?,
        })
    }
}

impl Db {
    /// Waits until somebody has asked for a preview, since this was called the last time. It may miss something, so
    /// look from time to time as well.
    pub async fn previews_due(&self) {
        self.previews_due.notified().await;
    }

    /// The one that has waited longest, but for what this server is `busy` with. One that a server has begun with
    /// [`MOST_TRIES`] times in vain fails, and is not among them. Those of a deleted workspace go with it.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn claim_preview(&self, busy: &BusyWith) -> Result<Option<PreviewJob>, DbError> {
        loop {
            // Whose account is gone has nobody in whose name it could be fetched.
            sqlx::query("UPDATE link_previews SET state = 'failed' WHERE state = 'waiting' AND asked_by IS NULL")
                .execute(&self.pool)
                .await?;
            let row: Option<JobRow> = sqlx::query_as(
                "UPDATE link_previews p SET tries = least(p.tries, 1000) + 1
                  WHERE (p.workspace_id, p.id) = (
                    SELECT n.workspace_id, n.id FROM link_previews n
                      JOIN workspaces w ON w.id = n.workspace_id AND w.deleted_at IS NULL
                     WHERE n.state = 'waiting' AND n.asked_by IS NOT NULL
                       AND n.id <> ALL($1) AND n.asked_by <> ALL($2) AND n.workspace_id <> ALL($3)
                     ORDER BY n.asked_at, n.id LIMIT 1 FOR UPDATE OF n SKIP LOCKED)
                 RETURNING p.workspace_id, p.page_id, p.id, p.asked_by, p.asked_at, p.href, p.tries",
            )
            .bind(busy.previews.iter().map(|it| it.0).collect::<Vec<_>>())
            .bind(busy.people.iter().map(|it| it.0).collect::<Vec<_>>())
            .bind(busy.workspaces.iter().map(|it| it.0).collect::<Vec<_>>())
            .fetch_optional(&self.pool)
            .await?;
            let Some(row) = row else {
                return Ok(None);
            };
            let tries = row.tries;
            let job = row.read()?;
            if tries <= MOST_TRIES {
                return Ok(Some(job));
            }
            tracing::error!(preview = %job.id.0, "a preview has stopped the server again and again");
            let nothing = PreviewCost::default();
            self.finish_preview(&job, PreviewOutcome::Failed, nothing)
                .await?;
        }
    }

    /// Takes back that a server has begun with `job`, which waits still. For a start that came to nothing because
    /// the database could not be reached: that says nothing about the link.
    ///
    /// # Errors
    ///
    /// Fails if the statement fails.
    pub async fn give_back_preview(&self, job: &PreviewJob) -> Result<(), DbError> {
        // One row by its key, to a smaller number: nobody decides anything from it but the next claim.
        sqlx::query(
            "UPDATE link_previews SET tries = tries - 1
              WHERE workspace_id = $1 AND id = $2 AND state = 'waiting' AND asked_at = $3 AND tries > 0",
        )
        .bind(job.workspace.0)
        .bind(job.id.0)
        .bind(job.asked_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Whether whoever asked can still edit the page, and it still waits. Nothing is fetched for anybody else.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn may_fetch_preview(&self, job: &PreviewJob) -> Result<bool, DbError> {
        let Some((tx, _page)) = self.write_as_asker(job).await? else {
            return Ok(false);
        };
        tx.undo().await;
        Ok(true)
    }

    /// A transaction that has the lock of the workspace, if this is still waiting.
    pub(super) async fn write_for_preview(
        &self,
        job: &PreviewJob,
    ) -> Result<Option<LockedTx>, DbError> {
        let begun = self.write_as_invitee(job.workspace, Unnamed::Machine).await;
        let mut tx = match begun {
            Err(DbError::Refused(Refusal::NO_WORKSPACE)) => return Ok(None),
            tx => tx?,
        };
        let waits: Option<i32> = sqlx::query_scalar(
            "SELECT 1 FROM link_previews
              WHERE workspace_id = $1 AND id = $2 AND state = 'waiting' AND asked_at = $3 FOR UPDATE",
        )
        .bind(job.workspace.0)
        .bind(job.id.0)
        .bind(job.asked_at)
        .fetch_optional(tx.conn())
        .await?;
        Ok(waits.map(|_one| tx))
    }

    /// The same in the name of whoever asked, with the page, if they can still edit it.
    pub(super) async fn write_as_asker(
        &self,
        job: &PreviewJob,
    ) -> Result<Option<(WorkspaceTx, LivePage)>, DbError> {
        let Some(mut tx) = self.write_for_preview(job).await? else {
            return Ok(None);
        };
        let is_enabled: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM link_previews p
                              JOIN users u ON u.id = p.asked_by AND u.disabled_at IS NULL
                             WHERE p.workspace_id = $1 AND p.id = $2 AND p.asked_by = $3)",
        )
        .bind(job.workspace.0)
        .bind(job.id.0)
        .bind(job.asked_by.0)
        .fetch_one(tx.conn())
        .await?;
        if !is_enabled {
            return Ok(None);
        }
        let mut tx = match tx.go_on_as(job.asked_by).await {
            Err(DbError::Refused(_)) => return Ok(None),
            tx => tx?,
        };
        match tx.live_page(job.page, AccessLevel::Edit).await {
            Ok(page) => Ok(Some((tx, page))),
            Err(DbError::Refused(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }
}
