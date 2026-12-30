//! What happens to an account's ways in when something about the account changes.
//!
//! The callers of the functions here have locked the account's row (`FOR NO KEY UPDATE`) in the same
//! transaction. So does everything that signs somebody in or connects an account before it decides,
//! and that way none of it gets past a change.

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{PasswordSignIn, SessionId, UserId};

use crate::write::WriteTx;
use crate::{AccountSignal, DbError};

/// Whether `policy` lets a password sign `user` in: everyone's, or only that of somebody whom another
/// admin made an admin. That the provider's group makes somebody one does not count, because a password
/// would then outlive the group.
pub(crate) async fn password_counts(
    conn: &mut PgConnection,
    user: UserId,
    policy: PasswordSignIn,
) -> Result<bool, DbError> {
    match policy {
        PasswordSignIn::Everyone => Ok(true),
        PasswordSignIn::Admins => Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM users WHERE id = $1 AND instance_role = 'admin')",
        )
        .bind(user.0)
        .fetch_one(conn)
        .await?),
    }
}

/// Ends every attempt to connect the account that is under way, whether the browser is still at the
/// provider or already at the last question. For a new password and for a disabled account.
pub(crate) async fn forget_attempts(conn: &mut PgConnection, user: UserId) -> Result<(), DbError> {
    sqlx::query("DELETE FROM sso_attempts WHERE user_id = $1")
        .bind(user.0)
        .execute(&mut *conn)
        .await?;
    sqlx::query("DELETE FROM sso_pending_links WHERE user_id = $1")
        .bind(user.0)
        .execute(conn)
        .await?;
    Ok(())
}

/// Disconnects the account from every provider, and does what [`forget_attempts`] does. For a
/// password reset, which is how somebody takes their account back: what an intruder connected must
/// not let them in again.
///
/// Delete the account's sessions first. One that began at a provider would otherwise be left over as
/// one that began with a password.
pub(crate) async fn forget_identities(
    conn: &mut PgConnection,
    user: UserId,
) -> Result<(), DbError> {
    forget_attempts(conn, user).await?;
    remember_disconnected(conn, user).await?;
    sqlx::query("DELETE FROM identities WHERE user_id = $1")
        .bind(user.0)
        .execute(conn)
        .await?;
    Ok(())
}

/// The account is about to be disconnected. The provider's list makes no second one for the same person then
/// (`sso/scim`), until somebody connects them again.
pub(super) async fn remember_disconnected(
    conn: &mut PgConnection,
    user: UserId,
) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO sso_disconnected (issuer, subject, user_id)
         SELECT issuer, subject, user_id FROM identities WHERE user_id = $1
         ON CONFLICT (issuer, subject) DO UPDATE SET user_id = excluded.user_id",
    )
    .bind(user.0)
    .execute(conn)
    .await?;
    Ok(())
}

/// Takes back what the provider's group gave, and says whether there was anything. For a change of
/// the role by another admin, whose own line in the log covers it. The next sign-in through the
/// provider gives it again to somebody who is still in the group.
pub(crate) async fn clear_admin_grant(
    conn: &mut PgConnection,
    user: UserId,
) -> Result<bool, DbError> {
    let cleared = sqlx::query(
        "UPDATE identities SET admin_group = NULL WHERE user_id = $1 AND admin_group IS NOT NULL",
    )
    .bind(user.0)
    .execute(conn)
    .await?;
    Ok(cleared.rows_affected() > 0)
}

/// Ends the account's sessions that began with a password, and announces each. For somebody whose
/// password no longer signs them in ([`PasswordSignIn::Admins`]).
pub(crate) async fn end_password_sessions(tx: &mut WriteTx, user: UserId) -> Result<(), DbError> {
    let ended: Vec<Uuid> = sqlx::query_scalar(
        "DELETE FROM sessions s
          WHERE s.user_id = $1
            AND NOT EXISTS (SELECT 1 FROM sso_sessions o WHERE o.session_id = s.id)
         RETURNING s.id",
    )
    .bind(user.0)
    .fetch_all(tx.conn())
    .await?;
    for id in ended {
        tx.signal(AccountSignal::SessionEnded(SessionId(id)));
    }
    Ok(())
}
