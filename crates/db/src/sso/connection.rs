//! The ways into one's own account.

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{ApiErrorCode, Disconnect, LinkState, PasswordSignIn, PasswordState, SessionId};

use super::accounts::{password_counts, remember_disconnected};
use super::proof::is_recent;
use super::rules::{Held, LAST_OWNER_FIRST, held};
use crate::identity::locks::lock_own_account;
use crate::write::retry;
use crate::{AccountSignal, Actor, Db, DbError, InstanceAudit, Refusal, SessionPrincipal};

const NOT_CONNECTED: Refusal =
    Refusal::new(ApiErrorCode::NotFound, "this account is not connected");
const ONLY_WAY_IN: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "this is the only way into the account",
);

/// How often it is tried to disconnect an account that signs in at the same time.
const TRIES: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Disconnected {
    Yes,
    GivenMeanwhile,
}

#[derive(sqlx::FromRow)]
struct WaysIn {
    has_password: bool,
    is_connected: bool,
    is_server_admin: bool,
    email: Option<String>,
    last_used_at: Option<OffsetDateTime>,
}

impl Db {
    /// Whether the account has a password, whether it is connected to the provider, and what would go with the
    /// connection.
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
        let held = held(&mut conn, principal.user_id(), None).await?;
        let disconnect = if !password_is_enough(&mut conn, principal, &ways, policy).await? {
            Disconnect::OnlyWayIn
        } else if held.iter().any(Held::is_needed) {
            Disconnect::LastOwner
        } else {
            Disconnect::Allowed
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
                gifts: held.into_iter().map(Held::into_gift).collect(),
                is_server_admin: ways.is_server_admin,
            }
        } else {
            LinkState::NotLinked
        };
        Ok((password, link))
    }

    /// Disconnects the account from the provider, and takes back everything that the rules for its groups gave:
    /// no rule looks at an account that is not connected, so it would be kept for good. Ends the other sessions
    /// that began there. This one stays, and from now on is like one that began with a password.
    ///
    /// Each workspace is a transaction of its own, and the connection goes last. If something fails on the way, the
    /// account is still connected, and has less than before: the next sign-in brings it back.
    ///
    /// # Errors
    ///
    /// `unauthenticated` if the session has ended meanwhile, `reauthenticate` if the person has not
    /// proven recently who they are, `not_found` if the account is not connected, `conflict` if
    /// nothing else would let them in: no password, or one that `policy` does not accept from them, and
    /// `last_owner` if a workspace would have no owner any more. Nothing has changed then. Otherwise fails if a
    /// query fails.
    pub async fn disconnect_identity(
        &self,
        principal: &SessionPrincipal,
        issuer: &str,
        policy: PasswordSignIn,
    ) -> Result<(), DbError> {
        for _ in 0..TRIES {
            for held in self.may_disconnect(principal, issuer, policy).await? {
                self.give_back(principal, held.workspace).await?;
            }
            let done = retry(|| self.disconnect_identity_once(principal, issuer, policy)).await?;
            if done == Disconnected::Yes {
                return Ok(());
            }
        }
        let error = anyhow::anyhow!("the account is given something each time it is disconnected");
        Err(DbError::Unavailable(error))
    }

    /// Makes sure that nothing stands in the way before anything is taken, and says what rules gave. It has the name
    /// of the change and is undone, so whoever asks for one that is made already is told so here.
    async fn may_disconnect(
        &self,
        principal: &SessionPrincipal,
        issuer: &str,
        policy: PasswordSignIn,
    ) -> Result<Vec<Held>, DbError> {
        let mut tx = self.write(principal).await?;
        require_leave(tx.conn(), principal, issuer, policy).await?;
        let held = held(tx.conn(), principal.user_id(), None).await?;
        if held.iter().any(Held::is_needed) {
            return Err(LAST_OWNER_FIRST.into());
        }
        Ok(held)
    }

    async fn disconnect_identity_once(
        &self,
        principal: &SessionPrincipal,
        issuer: &str,
        policy: PasswordSignIn,
    ) -> Result<Disconnected, DbError> {
        let mut tx = self.write(principal).await?;
        require_leave(tx.conn(), principal, issuer, policy).await?;
        // A sign-in has given something since. The next one has to wait for this, and finds no connection.
        let held = held(tx.conn(), principal.user_id(), None).await?;
        if !held.is_empty() {
            return Ok(Disconnected::GivenMeanwhile);
        }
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
        remember_disconnected(tx.conn(), user).await?;
        // What the provider's group gave goes with the row.
        sqlx::query("DELETE FROM identities WHERE user_id = $1 AND issuer = $2")
            .bind(user.0)
            .bind(issuer)
            .execute(tx.conn())
            .await?;
        InstanceAudit::SsoDisconnected { user }
            .record(tx.conn(), Actor::Account(user))
            .await?;
        tx.commit().await?;
        Ok(Disconnected::Yes)
    }
}

/// Locks the account, and refuses what may not or cannot be disconnected.
async fn require_leave(
    conn: &mut PgConnection,
    principal: &SessionPrincipal,
    issuer: &str,
    policy: PasswordSignIn,
) -> Result<(), DbError> {
    lock_own_account(conn, principal).await?;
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
                i.admin_group IS NOT NULL AS is_server_admin,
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
