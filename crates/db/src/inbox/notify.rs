//! Making notifications.

use std::collections::{BTreeMap, BTreeSet};

use uuid::Uuid;
use zettel_api::{CommentId, ThreadId, UserId};

use super::recipients::Why;
use crate::codec::decode;
use crate::tree::LivePage;
use crate::write::WorkspaceTx;
use crate::{DbError, WorkspaceSignal};

/// The only statement that makes a notification. Somebody who was told of this comment before is not told
/// again, which the index `notifications_comment` sees to.
///
/// **The ids of the notifications of a workspace are in the order in which they were written.** Whoever marks
/// everything up to one as read counts on that: nothing that came after it is marked. Each is made here, under
/// the lock of the workspace, by the clock of the database, and never before the newest one that the workspace
/// has: if the clock is not past that one, because it was set back or two were written in one millisecond, the
/// new ids are of the millisecond after it.
const TELL: &str =
    "INSERT INTO notifications (workspace_id, id, user_id, kind, page_id, thread_id, comment_id, actor_id)
     SELECT $1, uuidv7(GREATEST(interval '0', newest.at - clock_timestamp() + interval '1 millisecond')),
            told.user_id, told.kind, $2, $3, $4, $5
       FROM unnest($6::uuid[], $7::text[]) AS told (user_id, kind)
      CROSS JOIN (SELECT uuid_extract_timestamp((SELECT n.id FROM notifications n
                                                  WHERE n.workspace_id = $1
                                                  ORDER BY n.id DESC LIMIT 1)) AS at) newest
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
        let made: BTreeSet<UserId> = made.into_iter().map(UserId).collect();
        tx.signal(WorkspaceSignal::InboxChanged(made.into_iter().collect()));
    }
    Ok(count)
}
