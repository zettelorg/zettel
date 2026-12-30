//! Links with which somebody chooses a new password.

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{ApiTokenId, EmailAddress, ResetAccount, ResetToken, UserId};

use super::admin::has_admin_grant;
use crate::audit::{LinkEnd, record_apart};
use crate::once::{By, Unnamed};
use crate::public::end_links_of;
use crate::sso::accounts::forget_identities;
use crate::tenancy::end_all_invites_of;
use crate::write::retry;
use crate::{
    AccountSignal, Actor, Db, DbError, InstanceAdmin, InstanceAudit, NamedChange, PasswordHash,
    Refusal, SecretHash,
};

/// Who makes a reset link, and for which account.
#[derive(Debug, Clone, Copy)]
pub enum ResetIssuer<'a> {
    Admin(&'a InstanceAdmin, UserId),
    /// Someone with access to the machine, for an admin who is locked out.
    CommandLine(&'a EmailAddress),
}

impl From<ResetIssuer<'_>> for By {
    fn from(by: ResetIssuer<'_>) -> Self {
        match by {
            ResetIssuer::Admin(admin, _) => admin.into(),
            ResetIssuer::CommandLine(_) => Unnamed::Machine.into(),
        }
    }
}

/// Links that work now: not expired, and made on the command line, or by somebody who could still make
/// them, as an admin by hand or through the provider's group. A removed admin could otherwise come back
/// with a link they made before. `$1` is the hash of the token.
///
/// Whether the account is enabled does not matter: see [`Db::create_reset`].
macro_rules! usable_link {
    ($head:literal, $tail:literal) => {
        concat!(
            $head,
            " FROM password_resets r
               WHERE r.token_sha256 = $1 AND r.expires_at > now()
                 AND (r.created_by IS NULL OR EXISTS (
                       SELECT 1 FROM users m
                        WHERE m.id = r.created_by AND m.disabled_at IS NULL
                          AND (m.instance_role = 'admin' OR ",
            has_admin_grant!("m.id"),
            ")))",
            $tail
        )
    };
}

impl Db {
    /// Sets a new password with a reset link, which works once. It signs nobody in, and does not enable an
    /// account that is disabled: the answer says whether it is, because whoever had the link could only
    /// find out by failing to sign in.
    ///
    /// This is how somebody takes their account back, so nothing that let anybody in before still
    /// does: every session ends, the account's API tokens, the open invites and the reset links it made
    /// are deleted, and it is disconnected from its providers.
    ///
    /// # Errors
    ///
    /// [`Refusal::LINK_INVALID`] if the link is unknown, used, replaced or expired, or whoever made it is
    /// no admin any more. Otherwise fails if a query fails.
    pub async fn reset_password(
        &self,
        token: &SecretHash<ResetToken>,
        new: &PasswordHash,
        change: Option<NamedChange>,
    ) -> Result<ResetAccount, DbError> {
        retry(|| self.reset_password_once(token, new, change)).await
    }

    /// Whether a reset link works now. Ask before the new password is hashed, so that a made-up link
    /// costs nothing. [`Db::reset_password`] looks again.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn reset_link_valid(&self, token: &SecretHash<ResetToken>) -> Result<bool, DbError> {
        Ok(
            sqlx::query_scalar(usable_link!("SELECT EXISTS (SELECT 1", ")"))
                .bind(token.as_bytes())
                .fetch_one(&self.pool)
                .await?,
        )
    }

    async fn reset_password_once(
        &self,
        token: &SecretHash<ResetToken>,
        new: &PasswordHash,
        change: Option<NamedChange>,
    ) -> Result<ResetAccount, DbError> {
        let mut tx = self.write(By::Holder(change)).await?;
        let user = claim_link(tx.conn(), token).await?;
        tx.is_by(user).await?;
        let account = account_state(tx.conn(), user).await?;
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
        forget_links_made_by(tx.conn(), user).await?;
        forget_identities(tx.conn(), user).await?;
        // The provider cannot give the account back any more: only an admin can.
        sqlx::query("UPDATE users SET disabled_by_provider = FALSE WHERE id = $1")
            .bind(user.0)
            .execute(tx.conn())
            .await?;
        for (workspace, ended) in end_all_invites_of(tx.conn(), user).await? {
            record_apart(tx.conn(), workspace, &ended, Some(user)).await?;
        }
        // For the same reason: whoever held the account may have made one, to read on.
        end_links_of(&mut tx, user, LinkEnd::PasswordReset, Some(user)).await?;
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
        tx.commit().await?;
        Ok(account)
    }
}

/// Uses a link up, and returns its account with the row locked.
///
/// The accounts that decide whether it works are locked before it is looked at: the one it is for, and
/// whoever made it. Whatever takes the role of an admin away locks their account. A token names the same
/// two people for as long as it exists.
async fn claim_link(
    conn: &mut PgConnection,
    token: &SecretHash<ResetToken>,
) -> Result<UserId, DbError> {
    // In the order of their ids, so that two resets never wait for each other.
    sqlx::query(
        "SELECT 1 FROM users
          WHERE id IN (SELECT unnest(ARRAY[user_id, created_by]) FROM password_resets
                        WHERE token_sha256 = $1)
          ORDER BY id FOR NO KEY UPDATE",
    )
    .bind(token.as_bytes())
    .execute(&mut *conn)
    .await?;
    let user: Option<Uuid> = sqlx::query_scalar(usable_link!("DELETE", " RETURNING r.user_id"))
        .bind(token.as_bytes())
        .fetch_optional(conn)
        .await?;
    Ok(UserId(user.ok_or(Refusal::LINK_INVALID)?))
}

/// Whether the account, which is locked, is enabled.
async fn account_state(conn: &mut PgConnection, user: UserId) -> Result<ResetAccount, DbError> {
    let is_enabled: bool =
        sqlx::query_scalar("SELECT disabled_at IS NULL FROM users WHERE id = $1")
            .bind(user.0)
            .fetch_one(conn)
            .await?;
    Ok(if is_enabled {
        ResetAccount::Enabled
    } else {
        ResetAccount::Disabled
    })
}

/// Deletes the open reset link of the account.
pub(super) async fn forget_own_link(conn: &mut PgConnection, user: UserId) -> Result<(), DbError> {
    sqlx::query("DELETE FROM password_resets WHERE user_id = $1")
        .bind(user.0)
        .execute(conn)
        .await?;
    Ok(())
}

/// Deletes the open reset links that the account made for others, for whenever it stops being an admin,
/// or somebody else may have acted in its name. They would not work without its rights anyway, but come
/// back with them.
///
/// Call it after the statement that ends the sessions. Whoever is making a link holds the session, so
/// that one waits for them, and this one then sees the link.
pub(super) async fn forget_links_made_by(
    conn: &mut PgConnection,
    user: UserId,
) -> Result<(), DbError> {
    sqlx::query("DELETE FROM password_resets WHERE created_by = $1")
        .bind(user.0)
        .execute(conn)
        .await?;
    Ok(())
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
