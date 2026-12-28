//! Signing in.

use std::net::IpAddr;
use std::time::Duration;

use sqlx::PgConnection;
use subtle::ConstantTimeEq as _;
use uuid::Uuid;
use zettel_api::{ApiErrorCode, Me, PasswordSignIn, SessionId, SessionKind, UserId};

use crate::once::Unnamed;
use crate::sso::accounts::password_counts;
use crate::write::{WriteTx, retry};
use crate::{
    AccountSignal, ClientInfo, Db, DbError, PasswordHash, Refusal, SecretHash, SessionSecret,
    VerifiedPassword,
};

/// How long a session lasts at most, however often it is used. Its cookie lasts as long.
pub const SESSION_LIFETIME: Duration = Duration::from_secs(180 * 24 * 60 * 60);

/// The same for the command line, which keeps the secret in a file.
const COMMAND_LINE_LIFETIME: Duration = Duration::from_secs(12 * 60 * 60);

fn lifetime(kind: SessionKind) -> Duration {
    match kind {
        SessionKind::Browser => SESSION_LIFETIME,
        SessionKind::CommandLine => COMMAND_LINE_LIFETIME,
    }
}

/// A session about to be made.
#[derive(Debug, Clone, Copy)]
pub struct NewSession<'a> {
    pub token: &'a SecretHash<SessionSecret>,
    pub ip: Option<IpAddr>,
    /// Kept up to 400 characters.
    pub user_agent: Option<&'a str>,
    pub kind: SessionKind,
}

impl Refusal {
    /// For whoever fails to sign in with a password. The same for an account that does not exist or
    /// is disabled, so that nobody learns which addresses have one.
    pub const WRONG_CREDENTIALS: Self =
        Self::new(ApiErrorCode::InvalidCredentials, "wrong email or password");
}

impl Db {
    /// Signs `user` in, after they typed their password.
    ///
    /// Checking a password takes long enough for the account to be disabled or its password to be
    /// reset meanwhile, and a session made then would outlive that. So the account's row is locked
    /// here, which waits for such a change, and the hash compared once more.
    ///
    /// Whether `policy` lets a password sign this person in is decided under the same lock, for the
    /// same reason: somebody may take their admin role away meanwhile.
    ///
    /// `replaces` is the secret of the session that the browser has so far. Its cookie is overwritten, so
    /// nobody could sign out of that one there any more, and it ends in the same transaction.
    ///
    /// # Errors
    ///
    /// `invalid_credentials` if the account is gone or disabled, or has another password by now.
    /// [`Refusal::PASSWORD_SIGN_IN_OFF`] if the account has to use the provider. Otherwise fails if a
    /// query fails.
    pub async fn start_session(
        &self,
        user: UserId,
        password: &VerifiedPassword,
        session: NewSession<'_>,
        policy: PasswordSignIn,
        replaces: Option<&SecretHash<SessionSecret>>,
    ) -> Result<Me, DbError> {
        retry(|| self.start_session_once(user, password, session, policy, replaces)).await
    }

    async fn start_session_once(
        &self,
        user: UserId,
        password: &VerifiedPassword,
        session: NewSession<'_>,
        policy: PasswordSignIn,
        replaces: Option<&SecretHash<SessionSecret>>,
    ) -> Result<Me, DbError> {
        let mut tx = self.write(Unnamed::SigningIn).await?;
        if !lock_if_unchanged(tx.conn(), user, &password.hash().fingerprint()).await? {
            return Err(Refusal::WRONG_CREDENTIALS.into());
        }
        if !password_counts(tx.conn(), user, policy).await? {
            return Err(Refusal::PASSWORD_SIGN_IN_OFF.into());
        }
        end_replaced(&mut tx, replaces).await?;
        insert_session(tx.conn(), user, session).await?;
        let me = self.account_on(tx.conn(), user, None).await?;
        tx.commit().await?;
        Ok(me)
    }

    /// Signs out the browser with this secret. Does nothing if its session is gone already.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn end_session(&self, secret: &SecretHash<SessionSecret>) -> Result<(), DbError> {
        let mut tx = self.write(Unnamed::SigningOut).await?;
        end_replaced(&mut tx, Some(secret)).await?;
        tx.commit().await
    }
}

/// Ends the session that a browser had, if it had one and it is still there.
pub(crate) async fn end_replaced(
    tx: &mut WriteTx,
    secret: Option<&SecretHash<SessionSecret>>,
) -> Result<(), DbError> {
    let Some(secret) = secret else {
        return Ok(());
    };
    let ended: Option<Uuid> =
        sqlx::query_scalar("DELETE FROM sessions WHERE token_sha256 = $1 RETURNING id")
            .bind(secret.as_bytes())
            .fetch_optional(tx.conn())
            .await?;
    if let Some(id) = ended {
        tx.signal(AccountSignal::SessionEnded(SessionId(id)));
    }
    Ok(())
}

/// Locks the account's row, and says whether the account is enabled and the password that was checked
/// is still the one it has. `checked` is its [`PasswordHash::fingerprint`].
///
/// Whoever acts on a password that was checked a while ago asks this first, in the same transaction.
/// The lock waits for a reset that is under way, and keeps the next one waiting.
pub(crate) async fn lock_if_unchanged(
    conn: &mut PgConnection,
    user: UserId,
    checked: &[u8; 32],
) -> Result<bool, DbError> {
    let current: Option<Option<String>> = sqlx::query_scalar(
        "SELECT password_hash FROM users WHERE id = $1 AND disabled_at IS NULL
            FOR NO KEY UPDATE",
    )
    .bind(user.0)
    .fetch_optional(conn)
    .await?;
    let current = current.flatten().map(PasswordHash::try_from);
    Ok(current.is_some_and(|current| {
        current.is_ok_and(|current| current.fingerprint().as_slice().ct_eq(checked).into())
    }))
}

/// Stores a session. The caller has made sure, in the same transaction, that `user` may sign in.
pub(crate) async fn insert_session(
    conn: &mut PgConnection,
    user: UserId,
    session: NewSession<'_>,
) -> Result<SessionId, DbError> {
    let client = ClientInfo {
        ip: session.ip,
        user_agent: session.user_agent,
    };
    let id = SessionId::generate();
    sqlx::query(
        "INSERT INTO sessions (id, user_id, token_sha256, expires_at, ip, user_agent)
         VALUES ($1, $2, $3, now() + $6, $4::text::inet, $5)",
    )
    .bind(id.0)
    .bind(user.0)
    .bind(session.token.as_bytes())
    .bind(client.ip_text())
    .bind(client.short_user_agent())
    .bind(lifetime(session.kind))
    .execute(conn)
    .await?;
    Ok(id)
}
