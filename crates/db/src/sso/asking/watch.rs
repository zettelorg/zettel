//! Whether this is the database that the tokens were stored in, and as it was then.

use std::time::Duration;

use sqlx::PgConnection;

use crate::once::Unnamed;
use crate::write::retry;
use crate::{Db, DbError};

/// How often a server says that it is there. More often than [`GAP`], also if it has to wait for the provider.
const RENEWED: Duration = Duration::from_secs(30);

/// After this time without a server the database may be an older state that was put back. A server that is only started
/// anew takes less.
const GAP: Duration = Duration::from_secs(2 * 60);

/// What the last server has written down, next to what is so now.
#[derive(sqlx::FromRow)]
struct Watch {
    is_the_same_table: bool,
    is_unbroken: bool,
    is_recent: bool,
}

/// The Postgres that this is in, now.
struct Postgres {
    /// The one that it writes on.
    timeline: Option<String>,
    /// Two new ones give the same oid to what is put into both in the same way, so the oid alone tells no dump from another.
    cluster: Option<String>,
}

macro_rules! watch {
    () => {
        "SELECT table_oid = 'sso_refresh_tokens'::regclass::oid::bigint AND coalesce(cluster = $4, TRUE) AS is_the_same_table,
                seen_at > now() - $2 AND coalesce(timeline = $1, TRUE) AS is_unbroken,
                seen_at > now() - $3 AS is_recent
           FROM sso_watch"
    };
}

impl Db {
    /// Says that a server looks after the tokens. If nobody has for a while, or Postgres began another timeline, the
    /// provider may have taken any of them since they were stored, so a refusal says nothing before it has taken the
    /// token once. In a database that was made from a dump there may be another one with the same tokens, which are in
    /// use there. So they are deleted, and this one asks about nobody before they sign in.
    ///
    /// Call it before [`Db::ask_about`], and then every few seconds.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn watch_over_tokens(&self) -> Result<(), DbError> {
        let now = self.postgres().await?;
        let mut conn = self.pool.acquire().await?;
        let before = watch(&mut conn, &now, false).await?;
        drop(conn);
        if before.is_some_and(|it| it.is_the_same_table && it.is_unbroken && it.is_recent) {
            return Ok(());
        }
        retry(|| self.renew_watch_once(&now)).await
    }

    async fn renew_watch_once(&self, now: &Postgres) -> Result<(), DbError> {
        let mut tx = self.write(Unnamed::Machine).await?;
        let doubt = match watch(tx.conn(), now, true).await? {
            Some(it) if !it.is_the_same_table => Some("DELETE FROM sso_refresh_tokens"),
            // The first server that keeps tokens says so before it keeps any.
            None => None,
            Some(it) if it.is_unbroken => None,
            Some(_) => Some(
                "UPDATE sso_refresh_tokens
                    SET doubted_at = now(), refused_at = NULL, last_refused_at = NULL, logged_out_at = NULL",
            ),
        };
        if let Some(sql) = doubt {
            sqlx::query(sql).execute(tx.conn()).await?;
        }
        sqlx::query(
            "INSERT INTO sso_watch (table_oid, cluster, timeline)
             VALUES ('sso_refresh_tokens'::regclass::oid::bigint, $1, $2)
             ON CONFLICT (singleton) DO UPDATE
                SET seen_at = now(), table_oid = excluded.table_oid, cluster = excluded.cluster,
                    timeline = excluded.timeline",
        )
        .bind(&now.cluster)
        .bind(&now.timeline)
        .execute(tx.conn())
        .await?;
        tx.commit().await
    }

    async fn postgres(&self) -> Result<Postgres, DbError> {
        let timeline = "SELECT left(pg_walfile_name(pg_current_wal_lsn()), 8)";
        // `initdb` makes another one for each. Whoever copies the files of one copies it, too.
        let cluster = "SELECT system_identifier::text FROM pg_control_system()";
        Ok(Postgres {
            timeline: self.if_it_says(timeline).await?,
            cluster: self.if_it_says(cluster).await?,
        })
    }

    /// `None` where Postgres does not say it, as at some who run it for others.
    async fn if_it_says(&self, sql: &'static str) -> Result<Option<String>, DbError> {
        let said = sqlx::query_scalar(sql).fetch_one(&self.pool).await;
        match said.map_err(DbError::from) {
            Ok(said) => Ok(said),
            Err(DbError::Internal(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

async fn watch(
    conn: &mut PgConnection,
    now: &Postgres,
    is_changing: bool,
) -> Result<Option<Watch>, DbError> {
    let sql = if is_changing {
        concat!(watch!(), " FOR UPDATE")
    } else {
        watch!()
    };
    Ok(sqlx::query_as(sql)
        .bind(&now.timeline)
        .bind(GAP)
        .bind(RENEWED)
        .bind(&now.cluster)
        .fetch_optional(conn)
        .await?)
}
