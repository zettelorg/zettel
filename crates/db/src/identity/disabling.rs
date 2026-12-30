//! Disabling an account and enabling it again, whoever says so: an admin of the server, or the sign-in provider that
//! has let the person go.

use sqlx::PgConnection;
use zettel_api::{DisabledBy, UserId};

use super::resets::{forget_links_made_by, forget_own_link};
use crate::audit::LinkEnd;
use crate::public::end_links_of;
use crate::sso::accounts::forget_attempts;
use crate::write::WriteTx;
use crate::{AccountSignal, DbError};

/// The first lock of whoever changes who is an admin, or disables one: they take turns.
pub(crate) async fn lock_admins(conn: &mut PgConnection) -> Result<(), DbError> {
    sqlx::query("SELECT 1 FROM instance_settings FOR UPDATE")
        .execute(conn)
        .await?;
    Ok(())
}

/// Whether `user` is an enabled admin of the server whom another admin made one, and there is no other.
pub(crate) async fn is_last_admin(conn: &mut PgConnection, user: UserId) -> Result<bool, DbError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM users
                         WHERE instance_role = 'admin' AND disabled_at IS NULL AND id = $1)
            AND NOT EXISTS (SELECT 1 FROM users
                             WHERE instance_role = 'admin' AND disabled_at IS NULL AND id <> $1)",
    )
    .bind(user.0)
    .fetch_one(conn)
    .await?)
}

/// Disables the account, whose row is locked, and ends all that would let somebody in with it. The caller writes it
/// down, and has asked [`is_last_admin`].
///
/// If the provider says so, the account is only suspended, and may be back in an hour: nothing ends for good then. What
/// belongs to the account does nothing while it is disabled, whoever did that: its API tokens and invites, the reset
/// links that it made, and the public links that it keeps, which rest (`public/ends.rs`).
pub(crate) async fn disable_account(
    tx: &mut WriteTx,
    user: UserId,
    by: DisabledBy,
) -> Result<(), DbError> {
    sqlx::query("UPDATE users SET disabled_at = now(), disabled_by_provider = $2 WHERE id = $1")
        .bind(user.0)
        .bind(by == DisabledBy::Provider)
        .execute(tx.conn())
        .await?;
    sqlx::query("DELETE FROM sessions WHERE user_id = $1")
        .bind(user.0)
        .execute(tx.conn())
        .await?;
    forget_attempts(tx.conn(), user).await?;
    match by {
        DisabledBy::Provider => {}
        DisabledBy::Admin => {
            forget_own_link(tx.conn(), user).await?;
            forget_links_made_by(tx.conn(), user).await?;
            end_links_of(tx, user, LinkEnd::KeeperDisabled, None).await?;
        }
    }
    tx.signal(AccountSignal::UserDisabled(user));
    Ok(())
}

/// Enables the account, whose row is locked.
pub(crate) async fn enable_account(conn: &mut PgConnection, user: UserId) -> Result<(), DbError> {
    sqlx::query("UPDATE users SET disabled_at = NULL, disabled_by_provider = FALSE WHERE id = $1")
        .bind(user.0)
        .execute(conn)
        .await?;
    Ok(())
}
