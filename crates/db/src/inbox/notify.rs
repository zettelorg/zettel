//! Making notifications.

use std::collections::BTreeSet;

use uuid::Uuid;
use zettel_api::UserId;

use super::recipients::Told;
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

/// How many notifications one writer has in the inbox of one person in a workspace: the newest.
///
/// **What one writer does to the inbox of somebody else has an end.** A person keeps [`KEPT`](super::KEPT)
/// notifications in a workspace, and the older ones go. Without this, one writer could fill all of that room
/// and push out what everybody else told that person. With it they push out no more than this many, and only
/// from an inbox that is full.
pub const KEPT_OF_ONE: u32 = 100;

/// Of the notifications by the writer `$3` in the inboxes of the people `$2`, those beyond the newest `$4` of
/// each person. The index `notifications_of_one` has them in this order.
///
/// **The first one to go is looked for once for each person.** That is what `MATERIALIZED` says: the planner
/// may not put the search for it behind the join with the rows of the writer, where it runs once for each of
/// those. It did, as soon as it planned without knowing the people, which Postgres does by itself after a
/// statement has run a few times.
const TOO_MANY_OF_ONE: &str = "WITH first_to_go AS MATERIALIZED (
       SELECT told.user_id, first.id
         FROM unnest($2::uuid[]) AS told (user_id)
        CROSS JOIN LATERAL (
          SELECT m.id FROM notifications m
           WHERE m.workspace_id = $1 AND m.user_id = told.user_id AND m.actor_id = $3
           ORDER BY m.id DESC OFFSET $4 LIMIT 1
        ) first
     ) DELETE FROM notifications n USING first_to_go
        WHERE n.workspace_id = $1 AND n.user_id = first_to_go.user_id AND n.actor_id = $3
          AND n.id <= first_to_go.id";

/// Tells the people of `told` of the comment that it is about, each for its reason, and returns how many of
/// them are told now. They hear that their inbox has changed once the transaction commits.
///
/// In the same transaction the older notifications by this writer go from the inbox of each of them, beyond
/// [`KEPT_OF_ONE`]: that is true at every commit, and not an hour later.
pub(crate) async fn notify(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    told: &Told,
) -> Result<u32, DbError> {
    page.belongs_to(tx)?;
    let (people, kinds): (Vec<Uuid>, Vec<&str>) = told
        .people()
        .map(|(person, why)| (person.0, why.kind().as_str()))
        .unzip();
    if people.is_empty() {
        return Ok(0);
    }
    let (thread, comment) = told.at();
    let (workspace, writer) = (tx.scope().workspace_id().0, tx.scope().user_id().0);
    let made: Vec<Uuid> = sqlx::query_scalar(TELL)
        .bind(workspace)
        .bind(page.page_id().0)
        .bind(thread.0)
        .bind(comment.0)
        .bind(writer)
        .bind(people)
        .bind(kinds)
        .fetch_all(tx.conn())
        .await?;
    let count = decode(made.len())?;
    if made.is_empty() {
        return Ok(count);
    }
    sqlx::query(TOO_MANY_OF_ONE)
        .bind(workspace)
        .bind(&made)
        .bind(writer)
        .bind(i64::from(KEPT_OF_ONE))
        .execute(tx.conn())
        .await?;
    let made: BTreeSet<UserId> = made.into_iter().map(UserId).collect();
    tx.signal(WorkspaceSignal::InboxChanged(made.into_iter().collect()));
    Ok(count)
}

#[cfg(test)]
#[path = "notify_tests.rs"]
mod tests;
