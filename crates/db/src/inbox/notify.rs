//! Making notifications.

use std::collections::BTreeSet;

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{CommentId, PageId, ThreadId, UserId, WorkspaceId};

use super::recipients::Told;
use crate::comments::there;
use crate::tree::LivePage;
use crate::write::WorkspaceTx;
use crate::{Db, DbError, WorkspaceSignal};

/// The only statement that makes a notification. Somebody who was told of this comment before is not told
/// again, which the index `notifications_comment` sees to, nor of a mention in the text of a page, by the index
/// `notifications_mention`.
///
/// **The ids of the notifications of a workspace are in the order in which they were written.** Whoever marks
/// everything up to one as read counts on that: nothing that came after it is marked. Each is made here, under
/// the lock of the workspace, by the clock of the database, and never before the newest one that the workspace
/// has: if the clock is not past that one, because it was set back or two were written in one millisecond, the
/// new ids are of the millisecond after it.
const TELL: &str =
    "INSERT INTO notifications (workspace_id, id, user_id, kind, page_id, thread_id, comment_id, actor_id,
                                mention_id)
     SELECT $1, uuidv7(GREATEST(interval '0', newest.at - clock_timestamp() + interval '1 millisecond')),
            told.user_id, told.kind, $2, $3, $4, $5, told.mention_id
       FROM unnest($6::uuid[], $7::text[], $8::text[]) AS told (user_id, kind, mention_id)
      CROSS JOIN (SELECT uuid_extract_timestamp((SELECT n.id FROM notifications n
                                                  WHERE n.workspace_id = $1
                                                  ORDER BY n.id DESC LIMIT 1)) AS at) newest
     ON CONFLICT DO NOTHING
     RETURNING user_id";

/// Gives what was told of the thread `$2` new ids, as [`TELL`] would make them now. Until this transaction nobody
/// could see it: whoever marked everything up to a later one as read meanwhile has not seen these.
///
/// The save that makes a thread be there does not hold the lock of the workspace. So the order holds here but for
/// what somebody else is writing at this very moment, and not for as long as a mark waits to be stored.
const ANEW: &str = concat!(
    "UPDATE notifications n
        SET id = uuidv7(GREATEST(interval '0', newest.at - clock_timestamp() + interval '1 millisecond'))
       FROM comment_threads t, comments c,
            (SELECT uuid_extract_timestamp((SELECT o.id FROM notifications o
                                             WHERE o.workspace_id = $1
                                             ORDER BY o.id DESC LIMIT 1)) AS at) newest
      WHERE t.workspace_id = $1 AND t.id = $2 AND ",
    there!("t"),
    " AND c.workspace_id = $1 AND c.page_id = t.page_id AND c.thread_id = t.id
        AND n.workspace_id = $1 AND n.comment_id = c.id"
);

/// Puts what was told of a thread where it belongs in the inboxes of its people, in the transaction that makes the
/// thread be there: see [`ANEW`].
pub(crate) async fn tell_anew(
    conn: &mut PgConnection,
    (workspace, thread): (WorkspaceId, ThreadId),
) -> Result<(), DbError> {
    let told = sqlx::query(ANEW).bind(workspace.0).bind(thread.0);
    told.execute(conn).await?;
    Ok(())
}

/// How many notifications one writer has in the inbox of one person in a workspace: the newest.
///
/// **What one writer does to the inbox of somebody else has an end.** A person keeps [`KEPT`](super::KEPT)
/// notifications in a workspace, and the older ones go. Without this, one writer could fill all of that room
/// and push out what everybody else told that person. With it they push out no more than this many, and only
/// from an inbox that is full.
pub const KEPT_OF_ONE: u32 = 100;

/// Whether the notification `$n` takes room in the inbox of its person: its thread is there (`there!`), or its mention
/// stands in the text of its page. One of a mention that was taken out since is shown to nobody, and is there for when it
/// comes back.
macro_rules! takes_room {
    ($n:literal) => {
        concat!(
            "(EXISTS (SELECT 1 FROM comment_threads of_told WHERE of_told.workspace_id = ",
            $n,
            ".workspace_id AND of_told.id = ",
            $n,
            ".thread_id AND ",
            $crate::comments::there!("of_told"),
            ") OR EXISTS (SELECT 1 FROM page_mentions of_text WHERE of_text.workspace_id = ",
            $n,
            ".workspace_id AND of_text.page_id = ",
            $n,
            ".page_id AND of_text.mention_id = ",
            $n,
            ".mention_id AND of_text.stands))"
        )
    };
}
pub(super) use takes_room;

/// Of the notifications by the writer `$3` in the inboxes of the people `$2`, those beyond the newest `$4` of
/// each person. The index `notifications_of_one` has them in this order. One of a thread that is not there
/// yet is not counted, and does not go: it is in nobody's inbox, and takes nothing out of one. Nor is one of a
/// mention that was taken out of its text counted (`takes_room!`), but it goes with the others of its age.
///
/// **The first one to go is looked for once for each person.** That is what `MATERIALIZED` says: the planner
/// may not put the search for it behind the join with the rows of the writer, where it runs once for each of
/// those. It did, as soon as it planned without knowing the people, which Postgres does by itself after a
/// statement has run a few times.
const TOO_MANY_OF_ONE: &str = concat!(
    "WITH first_to_go AS MATERIALIZED (
       SELECT told.user_id, first.id
         FROM unnest($2::uuid[]) AS told (user_id)
        CROSS JOIN LATERAL (
          SELECT m.id FROM notifications m
           WHERE m.workspace_id = $1 AND m.user_id = told.user_id AND m.actor_id = $3 AND ",
    takes_room!("m"),
    "
           ORDER BY m.id DESC OFFSET $4 LIMIT 1
        ) first
     ) DELETE FROM notifications n USING first_to_go
        WHERE n.workspace_id = $1 AND n.user_id = first_to_go.user_id AND n.actor_id = $3
          AND n.id <= first_to_go.id
          AND (n.thread_id IS NULL OR EXISTS (
               SELECT 1 FROM comment_threads t
                WHERE t.workspace_id = n.workspace_id AND t.id = n.thread_id AND ",
    there!("t"),
    "))"
);

/// When the older notifications of a writer go from the inboxes of those who are told something new.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Thinning {
    /// In the transaction that tells them.
    Now,
    /// When the thread of the comment is there, which it is not yet: [`Db::thin_told_of`].
    OnceThere,
}

/// What one writer has done on a page, and who is told of it.
#[derive(Debug)]
pub(super) struct News<'a> {
    pub(super) page: PageId,
    /// What it is about, if it is a comment.
    pub(super) comment: Option<(ThreadId, CommentId)>,
    pub(super) writer: UserId,
    pub(super) people: Vec<Uuid>,
    /// Why, for each of them.
    pub(super) kinds: Vec<&'static str>,
    /// The mention in the text of the page, for each of them whom it is about.
    pub(super) mentions: Vec<Option<&'a str>>,
}

/// Writes the notifications, under the lock of the workspace, and returns who has one more.
async fn write(
    conn: &mut PgConnection,
    workspace: Uuid,
    news: News<'_>,
) -> Result<Vec<Uuid>, DbError> {
    let (thread, comment) = news.comment.unzip();
    let made = sqlx::query_scalar(TELL)
        .bind(workspace)
        .bind(news.page.0)
        .bind(thread.map(|thread| thread.0))
        .bind(comment.map(|comment| comment.0))
        .bind(news.writer.0)
        .bind(news.people)
        .bind(news.kinds)
        .bind(news.mentions)
        .fetch_all(conn)
        .await?;
    Ok(made)
}

/// The same, and the older notifications by this writer go from the inbox of each of them, beyond [`KEPT_OF_ONE`]:
/// that is true at every commit, and not an hour later.
pub(super) async fn tell(
    conn: &mut PgConnection,
    workspace: Uuid,
    news: News<'_>,
) -> Result<BTreeSet<UserId>, DbError> {
    let writer = news.writer;
    let made = write(&mut *conn, workspace, news).await?;
    if !made.is_empty() {
        sqlx::query(TOO_MANY_OF_ONE)
            .bind(workspace)
            .bind(&made)
            .bind(writer.0)
            .bind(i64::from(KEPT_OF_ONE))
            .execute(conn)
            .await?;
    }
    Ok(made.into_iter().map(UserId).collect())
}

/// Tells the people of `told` of the comment that it is about, each for its reason, as [`tell`] does. They hear that their
/// inbox has changed once the transaction commits.
///
/// For a comment whose thread is not there yet (`thinning`) the older notifications go once it is, right after the
/// commit that makes it so.
pub(crate) async fn notify(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    told: &Told,
    thinning: Thinning,
) -> Result<(), DbError> {
    page.belongs_to(tx)?;
    let (people, kinds): (Vec<Uuid>, Vec<&str>) = told
        .people()
        .map(|(person, why)| (person.0, why.kind().as_str()))
        .unzip();
    if people.is_empty() {
        return Ok(());
    }
    let workspace = tx.scope().workspace_id().0;
    let news = News {
        page: page.page_id(),
        comment: Some(told.at()),
        writer: tx.scope().user_id(),
        mentions: vec![None; people.len()],
        people,
        kinds,
    };
    let made = match thinning {
        Thinning::Now => tell(tx.conn(), workspace, news).await?,
        Thinning::OnceThere => {
            let made = write(tx.conn(), workspace, news).await?;
            made.into_iter().map(UserId).collect()
        }
    };
    if !made.is_empty() {
        tx.signal(WorkspaceSignal::InboxChanged(made.into_iter().collect()));
    }
    Ok(())
}

impl Db {
    /// Thins the inboxes of whoever was told of a thread that is there now and was not when they were told:
    /// what [`notify`] does at once for every other comment. Whenever it runs, and however often, it leaves
    /// what `notify` would: if it does not run, the next comment of that writer to that person does it.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub(crate) async fn thin_told_of(
        &self,
        (workspace, thread): (WorkspaceId, ThreadId),
    ) -> Result<(), DbError> {
        let told: Vec<(Uuid, Uuid)> = sqlx::query_as(concat!(
            "SELECT DISTINCT n.actor_id, n.user_id FROM notifications n
               JOIN comment_threads t ON t.workspace_id = n.workspace_id AND t.id = n.thread_id AND ",
            there!("t"),
            " WHERE n.workspace_id = $1 AND n.thread_id = $2 ORDER BY n.actor_id",
        ))
        .bind(workspace.0)
        .bind(thread.0)
        .fetch_all(&self.pool)
        .await?;
        for of_one in told.chunk_by(|one, other| one.0 == other.0) {
            let Some((writer, _)) = of_one.first() else {
                continue;
            };
            let people: Vec<Uuid> = of_one.iter().map(|(_, person)| *person).collect();
            sqlx::query(TOO_MANY_OF_ONE)
                .bind(workspace.0)
                .bind(people)
                .bind(writer)
                .bind(i64::from(KEPT_OF_ONE))
                .execute(&self.pool)
                .await?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "notify_tests.rs"]
mod tests;
