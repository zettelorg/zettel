//! What people were told of a comment, after its words changed.

use std::collections::BTreeSet;

use uuid::Uuid;
use zettel_api::UserId;

use super::recipients::{Told, readers_among};
use crate::tree::LivePage;
use crate::write::WorkspaceTx;
use crate::{DbError, WorkspaceSignal};

/// Of the notifications of the comment `$3` on the page `$2`, those of the people `$6`: each one whose person
/// the comment is still for says why it is now (`$4` with `$5`), and each unread one whose person it is for
/// no more goes. Whether one was read stays as it was, and one that was read stays.
const RETELL: &str = "WITH now AS (
       SELECT told.user_id, told.kind FROM unnest($4::uuid[], $5::text[]) AS told (user_id, kind)
        WHERE told.user_id = ANY($6)
     ), changed AS (
       UPDATE notifications n SET kind = now.kind FROM now
        WHERE n.workspace_id = $1 AND n.page_id = $2 AND n.comment_id = $3
          AND n.user_id = now.user_id AND n.kind <> now.kind
       RETURNING n.user_id
     ), gone AS (
       DELETE FROM notifications n
        WHERE n.workspace_id = $1 AND n.page_id = $2 AND n.comment_id = $3
          AND n.read_at IS NULL AND n.user_id = ANY($6)
          AND NOT EXISTS (SELECT 1 FROM now WHERE now.user_id = n.user_id)
       RETURNING n.user_id
     ) SELECT user_id FROM changed UNION SELECT user_id FROM gone";

/// Brings what the people `whose` were told of a comment to what it tells them now, after a change of its
/// words that mentions them, or mentions them no more. Nobody else's notification is touched.
///
/// **A mention that goes leaves what a comment without it would have left.** Whoever was mentioned and wrote
/// in the thread before is told of an answer from then on, and whoever made the page of a comment on their
/// page. Only somebody whom the comment is for no more loses the notification, and only one that they have
/// not read. Whoever had one that changed or went, and can read the page now, hears that their inbox changed.
pub(crate) async fn retell(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    told: &Told,
    whose: &BTreeSet<UserId>,
) -> Result<(), DbError> {
    page.belongs_to(tx)?;
    if whose.is_empty() {
        return Ok(());
    }
    let (people, kinds): (Vec<Uuid>, Vec<&str>) = told
        .reasons()
        .iter()
        .map(|(person, why)| (person.0, why.kind().as_str()))
        .unzip();
    let whose: Vec<Uuid> = whose.iter().map(|person| person.0).collect();
    let (_, comment) = told.at();
    let had: Vec<Uuid> = sqlx::query_scalar(RETELL)
        .bind(tx.scope().workspace_id().0)
        .bind(page.page_id().0)
        .bind(comment.0)
        .bind(people)
        .bind(kinds)
        .bind(whose)
        .fetch_all(tx.conn())
        .await?;
    let hear = readers_among(tx, page, had.into_iter().map(UserId)).await?;
    if !hear.is_empty() {
        tx.signal(WorkspaceSignal::InboxChanged(hear.into_iter().collect()));
    }
    Ok(())
}
