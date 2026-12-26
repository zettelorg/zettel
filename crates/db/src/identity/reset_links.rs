//! Making a link with which somebody chooses a new password.

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{ApiErrorCode, ResetToken, Timestamp, UserId};

use super::ResetIssuer;
use crate::principal::still_admin;
use crate::write::retry;
use crate::{Actor, Db, DbError, InstanceAudit, Refusal, SecretHash};

const DISABLED: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "this account is disabled: enable it first",
);

impl Db {
    /// Makes `token` the reset link of an account, instead of an older one, and says when it stops
    /// working: after 24 hours.
    ///
    /// # Errors
    ///
    /// `forbidden` if the admin is none any more, `not_found` for an unknown account, and `conflict`
    /// for one that is disabled. Otherwise fails if a query fails.
    pub async fn create_reset(
        &self,
        by: ResetIssuer<'_>,
        token: &SecretHash<ResetToken>,
    ) -> Result<Timestamp, DbError> {
        retry(|| self.create_reset_once(by, token)).await
    }

    async fn create_reset_once(
        &self,
        by: ResetIssuer<'_>,
        token: &SecretHash<ResetToken>,
    ) -> Result<Timestamp, DbError> {
        let mut tx = self.write().await?;
        let (user, actor) = lock_account(tx.conn(), by).await?;
        let expires_at: OffsetDateTime = sqlx::query_scalar(
            "INSERT INTO password_resets (token_sha256, user_id, created_by, expires_at)
             VALUES ($1, $2, $3, now() + interval '24 hours')
             ON CONFLICT ON CONSTRAINT password_resets_user_key DO UPDATE
                SET token_sha256 = excluded.token_sha256, created_by = excluded.created_by,
                    expires_at = excluded.expires_at
             RETURNING expires_at",
        )
        .bind(token.as_bytes())
        .bind(user.0)
        .bind(match actor {
            Actor::Account(admin) => Some(admin.0),
            Actor::CommandLine => None,
        })
        .fetch_one(tx.conn())
        .await?;
        InstanceAudit::ResetLinkCreated { user }
            .record(tx.conn(), actor)
            .await?;
        tx.commit().await?;
        Ok(expires_at.into())
    }

    /// Whether a reset link works now. Ask before the new password is hashed, so that a made-up link
    /// costs nothing. `reset_password` looks again.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn reset_link_valid(&self, token: &SecretHash<ResetToken>) -> Result<bool, DbError> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (
               SELECT 1 FROM password_resets r JOIN users u ON u.id = r.user_id
                WHERE r.token_sha256 = $1 AND r.expires_at > now() AND u.disabled_at IS NULL)",
        )
        .bind(token.as_bytes())
        .fetch_one(&self.pool)
        .await?)
    }
}

/// The account the link is for, with its row locked, and who makes the link. Disabling an account
/// deletes its link, and must not miss one that is just being made.
///
/// Every lock is taken before anything is decided, and before the admin is looked at again. The
/// account may be the admin's own: while this waits for its row, a password reset may end the very
/// session that asks, and a link stored after that would undo the reset.
async fn lock_account(
    conn: &mut PgConnection,
    by: ResetIssuer<'_>,
) -> Result<(UserId, Actor), DbError> {
    let (row, actor): (Option<(Uuid, bool)>, _) = match by {
        ResetIssuer::Admin(admin, user) => {
            // Waits for whoever changes admins, and not for others who make a link.
            sqlx::query("SELECT 1 FROM instance_settings FOR SHARE")
                .execute(&mut *conn)
                .await?;
            let row = sqlx::query_as(
                "SELECT id, disabled_at IS NULL FROM users WHERE id = $1 FOR NO KEY UPDATE",
            )
            .bind(user.0)
            .fetch_optional(&mut *conn)
            .await?;
            still_admin(conn, admin).await?;
            (row, Actor::Account(admin.user_id()))
        }
        ResetIssuer::CommandLine(email) => {
            let row = sqlx::query_as(
                "SELECT id, disabled_at IS NULL FROM users WHERE email = $1 FOR NO KEY UPDATE",
            )
            .bind(email.as_str())
            .fetch_optional(conn)
            .await?;
            (row, Actor::CommandLine)
        }
    };
    match row.ok_or(Refusal::NO_ACCOUNT)? {
        (id, true) => Ok((UserId(id), actor)),
        (_, false) => Err(DISABLED.into()),
    }
}
