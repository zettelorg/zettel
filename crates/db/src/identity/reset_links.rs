//! Making a link with which somebody chooses a new password.

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{ResetToken, Timestamp, UserId};

use super::ResetIssuer;
use crate::principal::still_admin;
use crate::write::retry;
use crate::{Actor, Db, DbError, InstanceAudit, Refusal, SecretHash};

impl Db {
    /// Makes `token` the reset link of an account, instead of an older one, and says when it stops
    /// working: after 24 hours.
    ///
    /// The account may be disabled, and stays so when the link is used. That is how a hacked one is given
    /// back: with a new password first, and enabled after that. The other way round there is a moment in
    /// which the old password works.
    ///
    /// # Errors
    ///
    /// `forbidden` if the admin is none any more, and `not_found` for an unknown account. Otherwise fails if a query fails.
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
        let mut tx = self.write(by).await?;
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
            Actor::CommandLine | Actor::Provider => None,
        })
        .fetch_one(tx.conn())
        .await?;
        InstanceAudit::ResetLinkCreated { user }
            .record(tx.conn(), actor)
            .await?;
        tx.commit().await?;
        Ok(expires_at.into())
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
    let (id, actor): (Option<Uuid>, _) = match by {
        ResetIssuer::Admin(admin, user) => {
            // Waits for whoever changes admins, and not for others who make a link.
            sqlx::query("SELECT 1 FROM instance_settings FOR SHARE")
                .execute(&mut *conn)
                .await?;
            let id = sqlx::query_scalar(
                "SELECT id FROM users WHERE id = $1 AND deleted_at IS NULL FOR NO KEY UPDATE",
            )
            .bind(user.0)
            .fetch_optional(&mut *conn)
            .await?;
            still_admin(conn, admin).await?;
            (id, Actor::Account(admin.user_id()))
        }
        ResetIssuer::CommandLine(email) => {
            let id = sqlx::query_scalar(
                "SELECT id FROM users WHERE email = $1 AND deleted_at IS NULL FOR NO KEY UPDATE",
            )
            .bind(email.as_str())
            .fetch_optional(conn)
            .await?;
            (id, Actor::CommandLine)
        }
    };
    Ok((UserId(id.ok_or(Refusal::NO_ACCOUNT)?), actor))
}
