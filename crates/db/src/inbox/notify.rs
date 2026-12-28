//! Making notifications.

use std::collections::BTreeMap;

use uuid::Uuid;
use zettel_api::{CommentId, ThreadId, UserId};

use super::recipients::Why;
use crate::codec::decode;
use crate::tree::LivePage;
use crate::write::WorkspaceTx;
use crate::{DbError, WorkspaceSignal};

/// The only statement that makes a notification. Its id is made here, under the lock of the workspace, so the
/// ids of a workspace are in the order in which its notifications were written: whoever marks everything up
/// to one as read marks nothing that came after it. Somebody who was told of this comment before is not told
/// again, which the index `notifications_comment` sees to.
const TELL: &str =
    "INSERT INTO notifications (workspace_id, id, user_id, kind, page_id, thread_id, comment_id, actor_id)
     SELECT $1, uuidv7(), told.user_id, told.kind, $2, $3, $4, $5
       FROM unnest($6::uuid[], $7::text[]) AS told (user_id, kind)
     ON CONFLICT DO NOTHING
     RETURNING user_id";

/// Tells these people of a comment of the caller, each for its reason, and returns how many of them are told
/// now. They hear that their inbox has changed once the transaction commits.
pub(crate) async fn notify(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    (thread, comment): (ThreadId, CommentId),
    told: &BTreeMap<UserId, Why>,
) -> Result<u32, DbError> {
    page.belongs_to(tx)?;
    if told.is_empty() {
        return Ok(0);
    }
    let people: Vec<Uuid> = told.keys().map(|person| person.0).collect();
    let kinds: Vec<&str> = told.values().map(|why| why.kind().as_str()).collect();
    let made: Vec<Uuid> = sqlx::query_scalar(TELL)
        .bind(tx.scope().workspace_id().0)
        .bind(page.page_id().0)
        .bind(thread.0)
        .bind(comment.0)
        .bind(tx.scope().user_id().0)
        .bind(people)
        .bind(kinds)
        .fetch_all(tx.conn())
        .await?;
    let count = decode(made.len())?;
    if !made.is_empty() {
        let made = made.into_iter().map(UserId).collect();
        tx.signal(WorkspaceSignal::InboxChanged(made));
    }
    Ok(count)
}
