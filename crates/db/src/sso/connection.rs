//! The ways into one's own account.

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{ApiErrorCode, Disconnect, LinkState, PasswordSignIn, PasswordState, SessionId};

use super::accounts::password_counts;
use super::proof::{hold_own_session, is_recent};
use crate::write::retry;
use crate::{AccountSignal, Actor, Db, DbError, InstanceAudit, Refusal, SessionPrincipal};

const NOT_CONNECTED: Refusal =
    Refusal::new(ApiErrorCode::NotFound, "this account is not connected");
const ONLY_WAY_IN: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "this is the only way into the account",
);

#[derive(sqlx::FromRow)]
struct WaysIn {
    has_password: bool,
    is_connected: bool,
    email: Option<String>,
    last_used_at: Option<OffsetDateTime>,
}

impl Db {
    /// Whether the account has a password, and whether it is connected to the provider.
    ///
    /// # Errors
    ///
    /// `unauthenticated` if the account is gone. Otherwise fails if a query fails.
    pub async fn account_sign_in(
        &self,
        principal: &SessionPrincipal,
        issuer: &str,
        policy: PasswordSignIn,
    ) -> Result<(PasswordState, LinkState), DbError> {
        let mut conn = self.pool.acquire().await?;
        let ways = ways_in(&mut conn, principal, issuer).await?;
        let disconnect = if password_is_enough(&mut conn, principal, &ways, policy).await? {
            Disconnect::Allowed
        } else {
            Disconnect::OnlyWayIn
        };
        let password = if ways.has_password {
            PasswordState::Set
        } else {
            PasswordState::NotSet
        };
        let link = if ways.is_connected {
            LinkState::Linked {
                email: ways.email,
                last_used_at: ways.last_used_at.map(Into::into),
                disconnect,
            }
        } else {
            LinkState::NotLinked
        };
        Ok((password, link))
    }

    /// Disconnects the account from the provider. Ends its other sessions that began there. This one
    /// stays, and from now on is like one that began with a password.
    ///
    /// # Errors
    ///
    /// `unauthenticated` if the session has ended meanwhile, `reauthenticate` if the person has not
    /// proven recently who they are, `not_found` if the account is not connected, and `conflict` if
    /// nothing else would let them in: no password, or one that `policy` does not accept from them.
    /// Otherwise fails if a query fails.
    pub async fn disconnect_identity(
        &self,
        principal: &SessionPrincipal,
        issuer: &str,
        policy: PasswordSignIn,
    ) -> Result<(), DbError> {
        retry(|| self.disconnect_identity_once(principal, issuer, policy)).await
    }

    async fn disconnect_identity_once(
        &self,
        principal: &SessionPrincipal,
        issuer: &str,
        policy: PasswordSignIn,
    ) -> Result<(), DbError> {
        let mut tx = self.write().await?;
        require_leave(tx.conn(), principal, issuer, policy).await?;
        let user = principal.user_id();
        let ended: Vec<Uuid> = sqlx::query_scalar(
            "DELETE FROM sessions s USING sso_sessions o
              WHERE o.session_id = s.id AND s.user_id = $1 AND o.issuer = $2 AND s.id <> $3
             RETURNING s.id",
        )
        .bind(user.0)
        .bind(issuer)
        .bind(principal.session_id().0)
        .fetch_all(tx.conn())
        .await?;
        for id in ended {
            tx.signal(AccountSignal::SessionEnded(SessionId(id)));
        }
        // What the provider's group gave goes with the row.
        sqlx::query("DELETE FROM identities WHERE user_id = $1 AND issuer = $2")
            .bind(user.0)
            .bind(issuer)
            .execute(tx.conn())
            .await?;
        InstanceAudit::SsoDisconnected { user }
            .record(tx.conn(), Actor::Account(user))
            .await?;
        tx.commit().await
    }
}

/// Locks the account, and refuses what may not or cannot be disconnected.
async fn require_leave(
    conn: &mut PgConnection,
    principal: &SessionPrincipal,
    issuer: &str,
    policy: PasswordSignIn,
) -> Result<(), DbError> {
    if !hold_own_session(conn, principal).await? {
        return Err(Refusal::SIGN_IN_FIRST.into());
    }
    if !is_recent(conn, principal).await? {
        return Err(Refusal::REAUTHENTICATE.into());
    }
    let ways = ways_in(conn, principal, issuer).await?;
    if !ways.is_connected {
        return Err(NOT_CONNECTED.into());
    }
    if !password_is_enough(conn, principal, &ways, policy).await? {
        return Err(ONLY_WAY_IN.into());
    }
    Ok(())
}

async fn ways_in(
    conn: &mut PgConnection,
    principal: &SessionPrincipal,
    issuer: &str,
) -> Result<WaysIn, DbError> {
    let ways: Option<WaysIn> = sqlx::query_as(
        "SELECT u.password_hash IS NOT NULL AS has_password, i.user_id IS NOT NULL AS is_connected,
                i.email, i.last_used_at
           FROM users u LEFT JOIN identities i ON i.user_id = u.id AND i.issuer = $2
          WHERE u.id = $1",
    )
    .bind(principal.user_id().0)
    .bind(issuer)
    .fetch_optional(conn)
    .await?;
    Ok(ways.ok_or(Refusal::SIGN_IN_FIRST)?)
}

async fn password_is_enough(
    conn: &mut PgConnection,
    principal: &SessionPrincipal,
    ways: &WaysIn,
    policy: PasswordSignIn,
) -> Result<bool, DbError> {
    Ok(ways.has_password && password_counts(conn, principal.user_id(), policy).await?)
}
