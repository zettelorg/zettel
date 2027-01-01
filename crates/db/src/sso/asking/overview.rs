//! Whom the server asks about, for its admins.

use time::OffsetDateTime;
use zettel_api::UnlinkedAccount;

use crate::sso::settle::UnlinkedRow;
use crate::{Db, DbError, InstanceAdmin};

/// Whom the server asks the provider about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskedAbout {
    pub people: u32,
    /// When it last answered about anybody.
    pub heard_at: Option<OffsetDateTime>,
    /// Enabled accounts that are connected, and that nobody can ask about before they sign in again.
    pub others: Vec<UnlinkedAccount>,
}

impl Db {
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn asked_about(
        &self,
        _admin: &InstanceAdmin,
        issuer: &str,
    ) -> Result<AskedAbout, DbError> {
        let mut conn = self.pool.acquire().await?;
        let (people, heard_at): (i64, Option<OffsetDateTime>) = sqlx::query_as(
            "SELECT count(*) FILTER (WHERE t.refused_at IS NULL), max(t.accepted_at)
               FROM sso_refresh_tokens t
               JOIN identities i ON i.issuer = t.issuer AND i.subject = t.subject
               JOIN users u ON u.id = i.user_id AND u.disabled_at IS NULL
              WHERE t.issuer = $1 AND t.closed_at IS NULL",
        )
        .bind(issuer)
        .fetch_one(&mut *conn)
        .await?;
        let rows: Vec<UnlinkedRow> = sqlx::query_as(
            "SELECT u.id, u.display_name, u.email
               FROM identities i JOIN users u ON u.id = i.user_id AND u.disabled_at IS NULL
              WHERE i.issuer = $1
                AND NOT EXISTS (SELECT 1 FROM sso_refresh_tokens t
                                 WHERE t.issuer = i.issuer AND t.subject = i.subject AND t.refused_at IS NULL
                                   AND t.closed_at IS NULL)
              ORDER BY u.email",
        )
        .bind(issuer)
        .fetch_all(&mut *conn)
        .await?;
        let others = rows.into_iter().map(UnlinkedAccount::try_from);
        Ok(AskedAbout {
            people: people.try_into().unwrap_or(u32::MAX),
            heard_at,
            others: others.collect::<Result<_, _>>()?,
        })
    }
}
