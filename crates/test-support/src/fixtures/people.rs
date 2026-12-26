//! Accounts that are signed in.

use sha2::{Digest as _, Sha256};
use sqlx::PgPool;
use sqlx::types::Uuid;
use zettel_api::{InstanceRole, SessionId, UserId};

/// The password of every [`Actor`].
pub const PASSWORD: &str = "correct horse battery";

/// Its hash, made once with the server's own parameters: hashing takes long enough to slow every
/// test down.
const PASSWORD_HASH: &str = "$argon2id$v=19$m=19456,t=2,p=1$tkAmFqqxmxFIbTpAiJxGEA$\
                             8NTxJwVlP1aXBlPpiTT2s8WCtIuRjTsGKNtFrDBUBi0";

/// Someone with an account and a session.
#[derive(Debug, Clone)]
pub struct Actor {
    pub id: UserId,
    /// `<name>@example.org`.
    pub email: String,
    pub session: SessionId,
    /// The secret of `session`, as it goes in the cookie.
    pub session_token: String,
}

impl Actor {
    /// The `Cookie` header that signs a request in, over plain HTTP.
    #[must_use]
    pub fn cookie(&self) -> String {
        format!("zettel_session={}", self.session_token)
    }

    /// Creates an account called `name`, and signs it in.
    ///
    /// # Errors
    ///
    /// Fails if the account cannot be stored, for example because `name` is in use.
    pub async fn create(pool: &PgPool, name: &str, role: InstanceRole) -> anyhow::Result<Self> {
        let id = UserId::generate();
        let email = format!("{}@example.org", name.to_lowercase());
        sqlx::query(
            "INSERT INTO users (id, email, display_name, instance_role, password_hash)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(id.0)
        .bind(&email)
        .bind(name)
        .bind(role.as_str())
        .bind(PASSWORD_HASH)
        .execute(pool)
        .await?;
        let (session, session_token) = sign_in(pool, id).await?;
        Ok(Self {
            id,
            email,
            session,
            session_token,
        })
    }

    /// The same person at another browser: the same account with a second session.
    ///
    /// # Errors
    ///
    /// Fails if the session cannot be stored.
    pub async fn elsewhere(&self, pool: &PgPool) -> anyhow::Result<Self> {
        let (session, session_token) = sign_in(pool, self.id).await?;
        Ok(Self {
            session,
            session_token,
            ..self.clone()
        })
    }
}

async fn sign_in(pool: &PgPool, user: UserId) -> anyhow::Result<(SessionId, String)> {
    let session = SessionId::generate();
    let token = hex::encode(random_bytes(session.0));
    sqlx::query(
        "INSERT INTO sessions (id, user_id, token_sha256, expires_at)
         VALUES ($1, $2, $3, now() + interval '1 day')",
    )
    .bind(session.0)
    .bind(user.0)
    .bind(stored_hash(&token))
    .execute(pool)
    .await?;
    Ok((session, token))
}

/// 32 bytes that differ for every id. Good enough for a test's secrets.
pub(crate) fn random_bytes(id: Uuid) -> [u8; 32] {
    Sha256::digest(id).into()
}

/// How the database holds a secret. The same rule as `zettel_db::SecretHash`, written out again so
/// that a change to that one breaks tests.
pub(crate) fn stored_hash(secret: &str) -> Vec<u8> {
    Sha256::digest(secret).to_vec()
}
