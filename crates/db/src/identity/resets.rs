//! Links with which somebody chooses a new password.

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{ApiTokenId, EmailAddress, ResetToken, UserId};

use crate::audit::record_invite_ended_by_reset;
use crate::sso::accounts::forget_identities;
use crate::tenancy::end_all_invites_of;
use crate::write::retry;
use crate::{
    AccountSignal, Actor, Db, DbError, InstanceAdmin, InstanceAudit, PasswordHash, Refusal,
    SecretHash,
};

/// Who makes a reset link, and for which account.
#[derive(Debug, Clone, Copy)]
pub enum ResetIssuer<'a> {
    Admin(&'a InstanceAdmin, UserId),
    /// Someone with access to the machine, for an admin who is locked out.
    CommandLine(&'a EmailAddress),
}

impl Db {
    /// Sets a new password with a reset link, which works once.
    ///
    /// This is how somebody takes their account back, so nothing that let anybody in before still
    /// does: every session ends, the account's API tokens and the open invites it made are deleted, and
    /// it is disconnected from its providers.
    ///
    /// # Errors
    ///
    /// [`Refusal::LINK_INVALID`] if the link is unknown, used, replaced or expired, or the account is
    /// disabled. Otherwise fails if a query fails.
    pub async fn reset_password(
        &self,
        token: &SecretHash<ResetToken>,
        new: &PasswordHash,
    ) -> Result<(), DbError> {
        retry(|| self.reset_password_once(token, new)).await
    }

    async fn reset_password_once(
        &self,
        token: &SecretHash<ResetToken>,
        new: &PasswordHash,
    ) -> Result<(), DbError> {
        let mut tx = self.write().await?;
        let user = claim_link(tx.conn(), token).await?;
        // The sessions go before the API tokens, each in a statement of its own. Somebody who is making
        // a token holds a lock on their session: this waits for them, and then sees that token too.
        set_password(tx.conn(), user, new).await?;
        sqlx::query("DELETE FROM sessions WHERE user_id = $1")
            .bind(user.0)
            .execute(tx.conn())
            .await?;
        let tokens: Vec<Uuid> =
            sqlx::query_scalar("DELETE FROM api_tokens WHERE user_id = $1 RETURNING id")
                .bind(user.0)
                .fetch_all(tx.conn())
                .await?;
        forget_identities(tx.conn(), user).await?;
        for (workspace, invite) in end_all_invites_of(tx.conn(), user).await? {
            record_invite_ended_by_reset(tx.conn(), workspace, invite, user).await?;
        }
        InstanceAudit::PasswordReset { user }
            .record(tx.conn(), Actor::Account(user))
            .await?;
        tx.signal(AccountSignal::UserSessionsEnded {
            user_id: user,
            except: None,
        });
        for id in tokens {
            tx.signal(AccountSignal::TokenEnded(ApiTokenId(id)));
        }
        tx.commit().await
    }
}

/// Uses a link up, and returns its account with the row locked. The account is locked before the
/// link is taken, like everywhere else, so the link is looked at twice: it may be replaced meanwhile.
async fn claim_link(
    conn: &mut PgConnection,
    token: &SecretHash<ResetToken>,
) -> Result<UserId, DbError> {
    let user: Option<Uuid> = sqlx::query_scalar(
        "SELECT u.id FROM users u
          WHERE u.disabled_at IS NULL
            AND u.id = (SELECT r.user_id FROM password_resets r WHERE r.token_sha256 = $1)
            FOR NO KEY UPDATE",
    )
    .bind(token.as_bytes())
    .fetch_optional(&mut *conn)
    .await?;
    let user = user.ok_or(Refusal::LINK_INVALID)?;
    let taken = sqlx::query(
        "DELETE FROM password_resets
          WHERE token_sha256 = $1 AND user_id = $2 AND expires_at > now()",
    )
    .bind(token.as_bytes())
    .bind(user)
    .execute(conn)
    .await?;
    if taken.rows_affected() == 0 {
        return Err(Refusal::LINK_INVALID.into());
    }
    Ok(UserId(user))
}

pub(super) async fn set_password(
    conn: &mut PgConnection,
    user: UserId,
    new: &PasswordHash,
) -> Result<(), DbError> {
    sqlx::query("UPDATE users SET password_hash = $2 WHERE id = $1")
        .bind(user.0)
        .bind(new.as_str())
        .execute(conn)
        .await?;
    Ok(())
}
