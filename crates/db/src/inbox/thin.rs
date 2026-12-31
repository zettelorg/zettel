//! Old notifications go.

use std::time::Duration;

use super::notify::takes_room;
use crate::Db;
use crate::cleanup::{BATCH, BATCHES, LIMIT};

/// How many notifications a person keeps in one workspace: the newest, read or not. Of one writer they are
/// never more than [`KEPT_OF_ONE`](super::KEPT_OF_ONE) of these, so no one writer fills this room.
pub const KEPT: u32 = 500;

/// How old a notification gets, read or not: 180 days.
pub const KEPT_FOR: Duration = Duration::from_secs(180 * 24 * 60 * 60);

/// Up to `$1` notifications that were written more than `$2` seconds ago.
const TOO_OLD: &str = "WITH old AS MATERIALIZED (
       SELECT workspace_id, id FROM notifications
        WHERE created_at <= now() - make_interval(secs => $2::double precision)
        LIMIT $1 FOR UPDATE SKIP LOCKED
     ) DELETE FROM notifications WHERE (workspace_id, id) IN (SELECT workspace_id, id FROM old)";

/// Up to `$1` notifications that `$2` newer ones of the same person in the same workspace come after. Only those that
/// somebody can see are counted (`takes_room!`): not one of a thread that is not there yet, and not one of a mention
/// that was taken out of its text. Of the latter a person has the newest `$2` besides, for when they come back.
const TOO_MANY: &str = concat!(
    "WITH crowded AS (
       SELECT workspace_id, user_id FROM notifications
        GROUP BY workspace_id, user_id HAVING count(*) > $2
     ), old AS MATERIALIZED (
       SELECT n.workspace_id, n.id FROM crowded
        CROSS JOIN (VALUES (TRUE), (FALSE)) AS of_those (take_room)
        CROSS JOIN LATERAL (
          SELECT k.id FROM notifications k
           WHERE k.workspace_id = crowded.workspace_id AND k.user_id = crowded.user_id
             AND (of_those.take_room OR k.mention_id IS NOT NULL)
             AND ",
    takes_room!("k"),
    " = of_those.take_room
           ORDER BY k.id DESC OFFSET $2 LIMIT 1
        ) first_to_go
         JOIN notifications n ON n.workspace_id = crowded.workspace_id AND n.user_id = crowded.user_id
                             AND n.id <= first_to_go.id
                             AND (of_those.take_room OR (n.mention_id IS NOT NULL AND NOT ",
    takes_room!("n"),
    "))
        LIMIT $1 FOR UPDATE OF n SKIP LOCKED
     ) DELETE FROM notifications WHERE (workspace_id, id) IN (SELECT workspace_id, id FROM old)"
);

impl Db {
    /// Deletes what `sql` finds for `number`, in parts, and returns how many rows went.
    async fn thin_by(&self, sql: &'static str, number: i64) -> anyhow::Result<u64> {
        let mut deleted = 0;
        for _ in 0..BATCHES {
            let batch = sqlx::query(sql)
                .bind(BATCH)
                .bind(number)
                .execute(&self.pool);
            let batch = tokio::time::timeout(LIMIT, batch).await??.rows_affected();
            deleted += batch;
            if batch < BATCH.unsigned_abs() {
                break;
            }
        }
        Ok(deleted)
    }

    /// Deletes the notifications that nobody keeps: those older than [`KEPT_FOR`], and those of a person in a
    /// workspace beyond the newest [`KEPT`], whether they were read or not. One that is unread is not kept
    /// longer: a row about a page that its person cannot open any more is unread for ever. Returns how many
    /// went.
    ///
    /// It goes in parts, can be stopped at any time and done again, and what is left when it stops waits for
    /// the next hour: the rows say themselves how old and how many they are. Nobody is told that their inbox
    /// has changed: what goes here was told long ago.
    ///
    /// # Errors
    ///
    /// Fails if a statement fails, or takes longer than a clean-up may.
    pub async fn thin_inboxes(&self) -> anyhow::Result<u64> {
        let seconds = i64::try_from(KEPT_FOR.as_secs())?;
        let old = self.thin_by(TOO_OLD, seconds).await?;
        Ok(old + self.thin_by(TOO_MANY, i64::from(KEPT)).await?)
    }
}
