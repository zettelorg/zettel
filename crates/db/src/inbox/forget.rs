//! Taking notifications away with what they are about.

use std::collections::BTreeSet;

use uuid::Uuid;
use zettel_api::{CommentId, NotificationKind, ThreadId, UserId};

use super::recipients::readers_among;
use crate::tree::LivePage;
use crate::write::WorkspaceTx;
use crate::{DbError, WorkspaceSignal};

/// What is not there any more.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Gone<'a> {
    /// A thread, with all of its comments.
    Thread(ThreadId),
    Comment(CommentId),
    /// A comment does not mention these people any more. Whoever has read that it did keeps that.
    Mentions {
        comment: CommentId,
        of: &'a BTreeSet<UserId>,
    },
}

/// Deletes the notifications about something on a page before it goes, so that none ever points at nothing,
/// and whoever had one hears that their inbox has changed. Only those hear it who can read the page now: for
/// everybody else the row was not there, and nothing has changed.
///
/// The rows would go with their comment anyway (`notifications_comment_fkey`). This is for the signal.
pub(crate) async fn forget(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    gone: Gone<'_>,
) -> Result<(), DbError> {
    page.belongs_to(tx)?;
    let (workspace, page_id) = (tx.scope().workspace_id().0, page.page_id().0);
    let had: Vec<Uuid> = match gone {
        Gone::Thread(thread) => {
            sqlx::query_scalar(
                "DELETE FROM notifications
                  WHERE workspace_id = $1 AND page_id = $2 AND thread_id = $3 RETURNING user_id",
            )
            .bind(workspace)
            .bind(page_id)
            .bind(thread.0)
            .fetch_all(tx.conn())
            .await?
        }
        Gone::Comment(comment) => {
            sqlx::query_scalar(
                "DELETE FROM notifications
                  WHERE workspace_id = $1 AND page_id = $2 AND comment_id = $3 RETURNING user_id",
            )
            .bind(workspace)
            .bind(page_id)
            .bind(comment.0)
            .fetch_all(tx.conn())
            .await?
        }
        Gone::Mentions { comment, of } => {
            if of.is_empty() {
                return Ok(());
            }
            let of: Vec<Uuid> = of.iter().map(|person| person.0).collect();
            sqlx::query_scalar(
                "DELETE FROM notifications
                  WHERE workspace_id = $1 AND page_id = $2 AND comment_id = $3 AND kind = $4
                    AND read_at IS NULL AND user_id = ANY($5)
                 RETURNING user_id",
            )
            .bind(workspace)
            .bind(page_id)
            .bind(comment.0)
            .bind(NotificationKind::CommentMention.as_str())
            .bind(of)
            .fetch_all(tx.conn())
            .await?
        }
    };
    let had: BTreeSet<UserId> = had.into_iter().map(UserId).collect();
    let hear = readers_among(tx, page, had).await?;
    if !hear.is_empty() {
        tx.signal(WorkspaceSignal::InboxChanged(hear.into_iter().collect()));
    }
    Ok(())
}
