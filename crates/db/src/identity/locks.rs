//! The locks on an account and its sessions, in the order that everybody takes them (see `write.rs`).

use sqlx::PgConnection;
use zettel_api::{SessionId, UserId};

use crate::{DbError, Refusal, SessionPrincipal};

/// Locks the account. `false` if it is disabled or gone.
pub(crate) async fn lock_enabled(conn: &mut PgConnection, user: UserId) -> Result<bool, DbError> {
    let enabled: Option<bool> =
        sqlx::query_scalar("SELECT disabled_at IS NULL FROM users WHERE id = $1 FOR NO KEY UPDATE")
            .bind(user.0)
            .fetch_optional(conn)
            .await?;
    Ok(enabled.unwrap_or(false))
}

/// Locks the account and then its session, and says whether the one is enabled and the other still lets
/// somebody in.
///
/// Whatever ends the session either comes first, or waits until this transaction is over: this is the
/// weakest lock that a `DELETE` waits for, and noting the last use does not. So may a deletion of several
/// sessions, each with a lock that the other wants: use `write::retry` when you delete others than this
/// one.
pub(crate) async fn lock_with_session(
    conn: &mut PgConnection,
    user: UserId,
    session: SessionId,
) -> Result<bool, DbError> {
    if !lock_enabled(conn, user).await? {
        return Ok(false);
    }
    let found: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM sessions WHERE id = $1 AND user_id = $2 AND expires_at > now()
            FOR KEY SHARE",
    )
    .bind(session.0)
    .bind(user.0)
    .fetch_optional(conn)
    .await?;
    Ok(found.is_some())
}

/// The same for whoever sent this request, and refuses them if their session has ended since it began.
/// Every change of one's own account begins with this: a body may take a while to arrive, and whoever was
/// signed out meanwhile must not change anything any more, least of all sign the others out.
pub(crate) async fn lock_own_account(
    conn: &mut PgConnection,
    principal: &SessionPrincipal,
) -> Result<(), DbError> {
    if lock_with_session(conn, principal.user_id(), principal.session_id()).await? {
        Ok(())
    } else {
        Err(Refusal::SIGN_IN_FIRST.into())
    }
}
