//! Storing what was found.

use uuid::Uuid;
use zettel_api::{AccessListId, PreviewDescription, PreviewHost, PreviewTitle};

use super::PreviewJob;
use crate::files::{Incoming, Purpose, Stored};
use crate::tree::announce_changed;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, PageSet, Refusal, WorkspaceSignal};

/// What came of a job.
#[derive(Debug)]
pub enum PreviewOutcome<'a> {
    Found(FoundPreview<'a>),
    /// What there was before stays.
    Failed,
}

/// What there is to show. Its texts are of the types that only cleaned and cut text of a stranger has, and its host
/// of the one that only the host of an address is.
#[derive(Debug)]
pub struct FoundPreview<'a> {
    pub host: &'a PreviewHost,
    pub title: Option<&'a PreviewTitle>,
    pub description: Option<&'a PreviewDescription>,
    /// All of its bytes are stored.
    pub picture: Option<(&'a Incoming, &'a Stored)>,
}

/// What it took, for the admins of the server.
#[derive(Debug, Clone, Copy, Default)]
pub struct PreviewCost {
    pub bytes: u64,
    pub led: LedTo,
}

/// Where a link led, or what it sent the server on to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LedTo {
    /// Only to addresses that this server goes to, as far as it got.
    #[default]
    Allowed,
    /// To one that it does not go to. Many of these may be somebody who looks around.
    NotAllowed,
}

/// Makes the bytes those of a picture. They are not compared with others of the workspace.
async fn keep_picture(
    tx: &mut WorkspaceTx,
    (incoming, stored): (&Incoming, &Stored),
) -> Result<Uuid, DbError> {
    let id = incoming.blob().id();
    let kept = sqlx::query(
        "UPDATE blobs SET state = 'picture', sha256 = $3, media_type = $4
          WHERE workspace_id = $1 AND id = $2 AND state = 'uploading'",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(id)
    .bind(&stored.sha256.0[..])
    .bind(stored.media.mime())
    .execute(tx.conn())
    .await?;
    if kept.rows_affected() == 0 {
        return Err(Refusal::UPLOAD_ENDED.into());
    }
    Ok(id)
}

/// Adds to what the server has done for this person today.
const COUNT: &str = "INSERT INTO link_preview_use AS u (workspace_id, user_id, day, made, failed, not_allowed, bytes)
     SELECT $1, id, (now() AT TIME ZONE 'UTC')::date, $3, $4, $5, $6 FROM users WHERE id = $2
     ON CONFLICT (workspace_id, user_id, day) DO UPDATE SET
            made = u.made + excluded.made, failed = u.failed + excluded.failed,
            not_allowed = u.not_allowed + excluded.not_allowed, bytes = u.bytes + excluded.bytes";

/// What a job came to, for the count.
#[derive(Debug, Clone, Copy)]
enum Came {
    Made,
    Failed,
}

async fn count(
    conn: &mut sqlx::PgConnection,
    job: &PreviewJob,
    came: Came,
    cost: PreviewCost,
) -> Result<(), DbError> {
    let (made, failed): (i32, i32) = match came {
        Came::Made => (1, 0),
        Came::Failed => (0, 1),
    };
    sqlx::query(COUNT)
        .bind(job.workspace.0)
        .bind(job.asked_by.0)
        .bind(made)
        .bind(failed)
        .bind(match cost.led {
            LedTo::Allowed => 0_i32,
            LedTo::NotAllowed => 1,
        })
        .bind(i64::try_from(cost.bytes).unwrap_or(i64::MAX))
        .execute(conn)
        .await?;
    Ok(())
}

impl Db {
    /// Takes room for a picture. `None` if the workspace has none, or whoever asked cannot edit the page any more.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn take_picture_room(
        &self,
        job: &PreviewJob,
        bytes: u64,
    ) -> Result<Option<Incoming>, DbError> {
        retry(|| async {
            let Some((mut tx, _)) = self.write_as_asker(job).await? else {
                return Ok(None);
            };
            let room = match self.take_room(&mut tx, Purpose::File, &[bytes]).await {
                Err(DbError::Refused(_)) => return Ok(None),
                room => room?,
            };
            tx.commit().await?;
            Ok(room.into_iter().next())
        })
        .await
    }

    /// Stores what came of a job, and announces its page. If whoever asked cannot edit the page any more, it has
    /// failed. Nothing happens if it does not wait any more, or is gone because its link is.
    ///
    /// # Errors
    ///
    /// Fails if less of the picture is stored than was announced, or a query fails.
    pub async fn finish_preview(
        &self,
        job: &PreviewJob,
        outcome: PreviewOutcome<'_>,
        cost: PreviewCost,
    ) -> Result<(), DbError> {
        let is_stored = match &outcome {
            PreviewOutcome::Failed => false,
            PreviewOutcome::Found(found) => {
                if let Some((incoming, stored)) = found.picture {
                    // Before the lock: nobody else can change it.
                    incoming.check(stored).await?;
                }
                retry(|| self.store_preview(job, found, cost)).await?
            }
        };
        if !is_stored {
            retry(|| self.fail_preview(job, cost)).await?;
        }
        // The picture that it had before.
        self.dropped.notify_one();
        Ok(())
    }

    /// Whether it was stored.
    async fn store_preview(
        &self,
        job: &PreviewJob,
        found: &FoundPreview<'_>,
        cost: PreviewCost,
    ) -> Result<bool, DbError> {
        let Some((mut tx, page)) = self.write_as_asker(job).await? else {
            return Ok(false);
        };
        let picture = match found.picture {
            Some(picture) => Some(keep_picture(&mut tx, picture).await?),
            None => None,
        };
        sqlx::query(
            "UPDATE link_previews SET state = 'ready', fetched_at = now(), host = $3, title = $4,
                    description = $5, picture_id = $6
              WHERE workspace_id = $1 AND id = $2",
        )
        .bind(job.workspace.0)
        .bind(job.id.0)
        .bind(found.host.as_str())
        .bind(found.title.map(PreviewTitle::as_str))
        .bind(found.description.map(PreviewDescription::as_str))
        .bind(picture)
        .execute(tx.conn())
        .await?;
        count(tx.conn(), job, Came::Made, cost).await?;
        announce_changed(&mut tx, [(job.page, page.list().effective())]);
        tx.commit().await?;
        Ok(true)
    }

    async fn fail_preview(&self, job: &PreviewJob, cost: PreviewCost) -> Result<(), DbError> {
        let Some(mut tx) = self.write_for_preview(job).await? else {
            return Ok(());
        };
        let list: Uuid = sqlx::query_scalar(
            "UPDATE link_previews v SET state = 'failed' FROM pages p
              WHERE v.workspace_id = $1 AND v.id = $2 AND p.workspace_id = $1 AND p.id = v.page_id
             RETURNING p.access_list_id",
        )
        .bind(job.workspace.0)
        .bind(job.id.0)
        .fetch_one(tx.conn())
        .await?;
        count(tx.conn(), job, Came::Failed, cost).await?;
        let list = AccessListId(list);
        tx.signal(WorkspaceSignal::Pages(PageSet::Changed {
            before: list,
            after: list,
            page_ids: vec![job.page],
        }));
        tx.commit().await
    }
}
