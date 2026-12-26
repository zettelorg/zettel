//! What people do about their own account: where it is signed in, and its password.

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{ApiErrorCode, SessionDevice, SessionId, SessionInfo};

use super::resets::{forget_links_made_by, forget_own_link, set_password};
use super::sessions::lock_if_unchanged;
use crate::sso::accounts::forget_attempts;
use crate::write::{WriteTx, retry};
use crate::{
    AccountSignal, Db, DbError, PasswordHash, Refusal, SecretHash, SessionPrincipal, SessionSecret,
    VerifiedPassword,
};

const NO_SESSION: Refusal = Refusal::new(ApiErrorCode::NotFound, "no such session");

#[derive(sqlx::FromRow)]
struct SessionRow {
    id: Uuid,
    created_at: OffsetDateTime,
    last_seen_at: OffsetDateTime,
    ip: Option<String>,
    user_agent: Option<String>,
}

impl SessionRow {
    fn seen_from(self, this: SessionId) -> SessionInfo {
        let id = SessionId(self.id);
        SessionInfo {
            id,
            device: if id == this {
                SessionDevice::This
            } else {
                SessionDevice::Other
            },
            created_at: self.created_at.into(),
            last_seen_at: self.last_seen_at.into(),
            ip: self.ip,
            user_agent: self.user_agent,
        }
    }
}

impl Db {
    /// The account's sessions that still let somebody in, the most recently used first.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn sessions(
        &self,
        principal: &SessionPrincipal,
    ) -> Result<Vec<SessionInfo>, DbError> {
        // When a session is over is also said in `principal.rs`.
        let rows: Vec<SessionRow> = sqlx::query_as(
            "SELECT id, created_at, last_seen_at, host(ip) AS ip, user_agent FROM sessions
              WHERE user_id = $1 AND expires_at > now()
                AND last_seen_at > now() - interval '30 days'
              ORDER BY last_seen_at DESC, id DESC",
        )
        .bind(principal.user_id().0)
        .fetch_all(&self.pool)
        .await?;
        let this = principal.session_id();
        Ok(rows.into_iter().map(|row| row.seen_from(this)).collect())
    }

    /// Signs out one of the account's sessions, which may be this one.
    ///
    /// # Errors
    ///
    /// `not_found` if there is no such session, or it is somebody else's, and
    /// [`Refusal::SIGN_IN_FIRST`] if this one has ended meanwhile. Otherwise fails if a query fails.
    pub async fn end_own_session(
        &self,
        principal: &SessionPrincipal,
        id: SessionId,
    ) -> Result<(), DbError> {
        retry(|| self.end_own_session_once(principal, id)).await
    }

    async fn end_own_session_once(
        &self,
        principal: &SessionPrincipal,
        id: SessionId,
    ) -> Result<(), DbError> {
        let mut tx = self.write().await?;
        lock_own_account(tx.conn(), principal).await?;
        let ended = sqlx::query("DELETE FROM sessions WHERE id = $1 AND user_id = $2")
            .bind(id.0)
            .bind(principal.user_id().0)
            .execute(tx.conn())
            .await?;
        if ended.rows_affected() == 0 {
            return Err(NO_SESSION.into());
        }
        tx.signal(AccountSignal::SessionEnded(id));
        tx.commit().await
    }

    /// Signs the account out everywhere but here.
    ///
    /// # Errors
    ///
    /// [`Refusal::SIGN_IN_FIRST`] if this session has ended meanwhile. Otherwise fails if a query
    /// fails.
    pub async fn end_other_sessions(&self, principal: &SessionPrincipal) -> Result<(), DbError> {
        retry(|| self.end_other_sessions_once(principal)).await
    }

    async fn end_other_sessions_once(&self, principal: &SessionPrincipal) -> Result<(), DbError> {
        let mut tx = self.write().await?;
        lock_own_account(tx.conn(), principal).await?;
        end_all_but(&mut tx, principal).await?;
        tx.commit().await
    }

    /// Sets a new password for somebody who has just typed the old one, and gives their session the new
    /// `secret`. Without that, a copy of the cookie would go on working. Whoever else got in with the
    /// old one is out: the other sessions end, and an open reset link, the links that the account made
    /// for others and attempts to connect it to a provider are deleted.
    ///
    /// # Errors
    ///
    /// `invalid_credentials` if the account has another password by now, and
    /// [`Refusal::SIGN_IN_FIRST`] if it is disabled or this session has ended. Otherwise fails if a
    /// query fails.
    pub async fn change_password(
        &self,
        principal: &SessionPrincipal,
        password: &VerifiedPassword,
        new: &PasswordHash,
        secret: &SecretHash<SessionSecret>,
    ) -> Result<(), DbError> {
        retry(|| self.change_password_once(principal, password, new, secret)).await
    }

    async fn change_password_once(
        &self,
        principal: &SessionPrincipal,
        password: &VerifiedPassword,
        new: &PasswordHash,
        secret: &SecretHash<SessionSecret>,
    ) -> Result<(), DbError> {
        let user = principal.user_id();
        let mut tx = self.write().await?;
        lock_own_account(tx.conn(), principal).await?;
        if !lock_if_unchanged(tx.conn(), user, &password.hash().fingerprint()).await? {
            return Err(Refusal::WRONG_CURRENT_PASSWORD.into());
        }
        set_password(tx.conn(), user, new).await?;
        end_all_but(&mut tx, principal).await?;
        renew_session(tx.conn(), principal.session_id(), secret).await?;
        forget_own_link(tx.conn(), user).await?;
        forget_links_made_by(tx.conn(), user).await?;
        forget_attempts(tx.conn(), user).await?;
        tx.commit().await
    }
}

impl Refusal {
    /// For somebody who is signed in and mistypes their password.
    pub const WRONG_CURRENT_PASSWORD: Self = Self::new(
        ApiErrorCode::InvalidCredentials,
        "the current password is wrong",
    );
}

/// Locks the account and the session that asks, and refuses one that has ended since the request began.
/// Every change of one's own account begins with this: a body may take a while to arrive, and whoever
/// was signed out meanwhile must not change anything any more, least of all sign the others out.
///
/// Whatever ends the session either comes first, or waits until this transaction is over. So may a
/// deletion of several sessions, each with a lock that the other wants: use [`retry`] when you delete
/// others than this one.
pub(super) async fn lock_own_account(
    conn: &mut PgConnection,
    principal: &SessionPrincipal,
) -> Result<(), DbError> {
    let is_enabled: Option<bool> =
        sqlx::query_scalar("SELECT disabled_at IS NULL FROM users WHERE id = $1 FOR NO KEY UPDATE")
            .bind(principal.user_id().0)
            .fetch_optional(&mut *conn)
            .await?;
    // The weakest lock that a `DELETE` waits for.
    let session: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM sessions WHERE id = $1 AND expires_at > now() FOR KEY SHARE",
    )
    .bind(principal.session_id().0)
    .fetch_optional(conn)
    .await?;
    if is_enabled == Some(true) && session.is_some() {
        Ok(())
    } else {
        Err(Refusal::SIGN_IN_FIRST.into())
    }
}

/// Gives a session another secret, and with it another id.
///
/// The secret alone would not be enough. A request that came in with the old one may still be waiting for
/// its body or for a lock, and every check that follows looks its session up by the id. So the id has to go
/// as well: such a request then finds no session. And because the id is the key, this waits for everybody
/// who holds the session (`FOR KEY SHARE`), and what comes after it sees what they did.
///
/// What belongs to the session follows it (`ON UPDATE CASCADE`), like its connection to the provider.
async fn renew_session(
    conn: &mut PgConnection,
    old: SessionId,
    secret: &SecretHash<SessionSecret>,
) -> Result<(), DbError> {
    sqlx::query("UPDATE sessions SET id = $2, token_sha256 = $3 WHERE id = $1")
        .bind(old.0)
        .bind(SessionId::generate().0)
        .bind(secret.as_bytes())
        .execute(conn)
        .await?;
    Ok(())
}

/// Ends every session of the account but the one that asks, and announces it.
///
/// After a change of the password that session has another id, but it is announced under the old one: the
/// person's open sockets know no other. They end at their next check, when the browser has its new cookie.
/// If they ended now, it would ask who is signed in with the old one, and hear that nobody is.
async fn end_all_but(tx: &mut WriteTx, this: &SessionPrincipal) -> Result<(), DbError> {
    let (user_id, session_id) = (this.user_id(), this.session_id());
    sqlx::query("DELETE FROM sessions WHERE user_id = $1 AND id <> $2")
        .bind(user_id.0)
        .bind(session_id.0)
        .execute(tx.conn())
        .await?;
    tx.signal(AccountSignal::UserSessionsEnded {
        user_id,
        except: Some(session_id),
    });
    Ok(())
}
