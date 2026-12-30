//! Whether the provider has gone through all that it has, and what this server may take from that.
//!
//! A provider that keeps such a list goes through everything now and then: authentik every four hours, and whenever it is
//! told to. It reads the whole list first, then sends every person, and then compares every group. This server cannot be
//! told that it has begun or is done, so it notes when somebody begins to read all people (`round_at`), when each person
//! was last sent (`sent_at`) and when each group was last written or read alone (`checked_at`).
//!
//! A round counts as **complete** once most people and most groups have come since it began, and nothing more has come for
//! a while. That is a guess, and a request can be lost on the way. So **nobody loses anything by silence.** What follows is
//! only that an admin sees, in the list of those who wait for a decision (`hold.rs`):
//!
//! - whoever was not sent while the others were: they may be deleted there, and the message was lost, or came before the
//!   backup that this database was put back from;
//! - whoever has something because of a group in which the provider does not have them, without ever having said that they
//!   have left it: that may have been before the list began.
//!
//! A provider that never does this gives no such sign.

use std::time::Duration;

use sqlx::PgConnection;

use super::gave::know_all;
use crate::once::Unnamed;
use crate::write::retry;
use crate::{Db, DbError};

/// If nothing has come for so long, nothing more comes. The next step of a large synchronisation is seconds away.
const QUIET: Duration = Duration::from_mins(10);

/// Changes that come one by one never leave a server quiet. By then, everything has been sent.
const LONG: Duration = Duration::from_hours(2);

const IS_COMPLETE: &str = "SELECT EXISTS (
    SELECT 1 FROM scim_access a
      CROSS JOIN LATERAL (SELECT count(*) AS all_of_them, count(*) FILTER (WHERE sent_at >= a.round_at) AS came,
                                 max(sent_at) AS last
                            FROM scim_people WHERE issuer = a.issuer AND is_listed) p
      CROSS JOIN LATERAL (SELECT count(*) AS all_of_them, count(*) FILTER (WHERE checked_at >= a.round_at) AS came,
                                 max(checked_at) AS last
                            FROM scim_groups WHERE issuer = a.issuer) g
     WHERE a.issuer = $1 AND a.round_at > coalesce(a.settled_round_at, '-infinity')
       AND p.came > 0 AND 2 * p.came >= p.all_of_them AND 2 * g.came >= g.all_of_them - 1
       AND (greatest(a.round_at, p.last, g.last) < now() - $2::interval OR a.round_at < now() - $3::interval))";

impl Db {
    /// Somebody begins to read everybody on the list.
    pub(super) async fn begin_scim_round(&self, issuer: &str) -> Result<(), DbError> {
        sqlx::query("UPDATE scim_access SET round_at = now() WHERE issuer = $1")
            .bind(issuer)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Draws the conclusions from a synchronisation that is complete, once for each. `false` if there is none.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn settle_scim_round(&self, issuer: &str) -> Result<bool, DbError> {
        // Without waiting for the provider, which writes the list at any time.
        let mut conn = self.pool.acquire().await?;
        if !is_complete(&mut conn, issuer).await? {
            return Ok(false);
        }
        drop(conn);
        retry(|| self.settle_scim_round_once(issuer)).await
    }

    async fn settle_scim_round_once(&self, issuer: &str) -> Result<bool, DbError> {
        let mut tx = self.write(Unnamed::Machine).await?;
        super::access::lock_list(tx.conn()).await?;
        if !is_complete(tx.conn(), issuer).await? {
            return Ok(false);
        }
        know_all(tx.conn(), issuer).await?;
        sqlx::query("UPDATE scim_access SET settled_round_at = round_at WHERE issuer = $1")
            .bind(issuer)
            .execute(tx.conn())
            .await?;
        tx.commit().await?;
        Ok(true)
    }
}

async fn is_complete(conn: &mut PgConnection, issuer: &str) -> Result<bool, DbError> {
    Ok(sqlx::query_scalar(IS_COMPLETE)
        .bind(issuer)
        .bind(QUIET)
        .bind(LONG)
        .fetch_one(conn)
        .await?)
}
