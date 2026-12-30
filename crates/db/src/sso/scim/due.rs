//! For whom the rules have to be looked at, because of what the provider has said by itself.

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::UserId;

use crate::{Db, DbError};

/// Somebody for whom that is so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Due {
    pub user: UserId,
    /// Their groups at the provider, as it named them last.
    pub groups: Vec<String>,
    since: OffsetDateTime,
}

impl Db {
    /// The next ones, the longest first. Whoever is suspended waits until they are back.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn due_to_follow(&self, issuer: &str, most: u32) -> Result<Vec<Due>, DbError> {
        let rows: Vec<(Uuid, Vec<String>, OffsetDateTime)> = sqlx::query_as(
            "SELECT i.user_id, i.provider_groups, i.follow_due_at
               FROM identities i JOIN users u ON u.id = i.user_id AND u.disabled_at IS NULL
              WHERE i.issuer = $1 AND i.follow_due_at IS NOT NULL AND i.provider_groups IS NOT NULL
              ORDER BY i.follow_due_at, i.user_id LIMIT $2",
        )
        .bind(issuer)
        .bind(i64::from(most))
        .fetch_all(&self.pool)
        .await?;
        let due = rows.into_iter().map(|(user, groups, since)| Due {
            user: UserId(user),
            groups,
            since,
        });
        Ok(due.collect())
    }

    /// The rules were looked at for them. If something was said about them since, they stay due.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn was_followed(&self, issuer: &str, due: &Due) -> Result<(), DbError> {
        sqlx::query(
            "UPDATE identities SET follow_due_at = NULL
              WHERE issuer = $1 AND user_id = $2 AND follow_due_at = $3",
        )
        .bind(issuer)
        .bind(due.user.0)
        .bind(due.since)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// It did not work for them. Everybody else who is due comes first now.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn is_due_later(&self, issuer: &str, due: &Due) -> Result<(), DbError> {
        sqlx::query(
            "UPDATE identities SET follow_due_at = clock_timestamp()
              WHERE issuer = $1 AND user_id = $2 AND follow_due_at = $3",
        )
        .bind(issuer)
        .bind(due.user.0)
        .bind(due.since)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

/// The rules have changed, so they are looked at for everybody on the list. Whoever else the provider can be asked about
/// is asked about.
pub(in crate::sso) async fn everybody_is_due(
    conn: &mut PgConnection,
    issuer: &str,
) -> Result<(), DbError> {
    sqlx::query(
        "UPDATE identities i SET follow_due_at = clock_timestamp()
           FROM scim_people p
          WHERE i.issuer = $1 AND p.issuer = i.issuer AND p.subject = i.subject AND i.provider_groups IS NOT NULL",
    )
    .bind(issuer)
    .execute(conn)
    .await?;
    Ok(())
}
