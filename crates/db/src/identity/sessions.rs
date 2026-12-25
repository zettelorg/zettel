//! Signing in.

use std::net::IpAddr;

use zettel_api::{ApiErrorCode, Me, SessionId, UserId};

use crate::write::WriteTx;
use crate::{ClientInfo, Db, DbError, Refusal, SecretHash};

/// A session about to be made.
#[derive(Debug, Clone, Copy)]
pub struct NewSession<'a> {
    pub token: &'a SecretHash,
    pub ip: Option<IpAddr>,
    /// Kept up to 400 characters.
    pub user_agent: Option<&'a str>,
}

const WRONG_CREDENTIALS: Refusal =
    Refusal::new(ApiErrorCode::InvalidCredentials, "wrong email or password");

impl Db {
    /// Signs `user` in, after their password was checked against `verified_hash`.
    ///
    /// Checking a password takes long enough for the account to be disabled or its password to be
    /// reset meanwhile, and a session made then would outlive that. So the account's row is locked
    /// here, which waits for such a change, and the hash compared once more.
    ///
    /// # Errors
    ///
    /// `invalid_credentials` if the account is gone or disabled, or has another password by now.
    /// Otherwise fails if a query fails.
    pub async fn start_session(
        &self,
        user: UserId,
        verified_hash: &str,
        session: NewSession<'_>,
    ) -> Result<Me, DbError> {
        let mut tx = self.write().await?;
        let current: Option<Option<String>> = sqlx::query_scalar(
            "SELECT password_hash FROM users WHERE id = $1 AND disabled_at IS NULL
                FOR NO KEY UPDATE",
        )
        .bind(user.0)
        .fetch_optional(tx.conn())
        .await?;
        if current.flatten().as_deref() != Some(verified_hash) {
            return Err(WRONG_CREDENTIALS.into());
        }
        insert_session(&mut tx, user, session).await?;
        tx.commit().await?;
        self.account(user).await
    }
}

/// Stores a session that ends after 180 days at the latest. The caller has made sure, in the same
/// transaction, that `user` may sign in.
pub(crate) async fn insert_session(
    tx: &mut WriteTx,
    user: UserId,
    session: NewSession<'_>,
) -> Result<SessionId, DbError> {
    let client = ClientInfo {
        ip: session.ip,
        user_agent: session.user_agent,
    };
    let id = SessionId::new();
    sqlx::query(
        "INSERT INTO sessions (id, user_id, token_sha256, expires_at, ip, user_agent)
         VALUES ($1, $2, $3, now() + interval '180 days', $4::text::inet, $5)",
    )
    .bind(id.0)
    .bind(user.0)
    .bind(session.token.as_bytes())
    .bind(client.ip_text())
    .bind(client.short_user_agent())
    .execute(tx.conn())
    .await?;
    Ok(id)
}
