//! Accounts that are signed in.

use sha2::{Digest as _, Sha256};
use sqlx::PgPool;
use sqlx::types::Uuid;
use zettel_api::{InstanceRole, SessionId, UserId};

/// Someone with an account and a session. The account has no password, so hashing one never slows
/// a test down.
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
    /// Creates an account called `name`, and signs it in.
    ///
    /// # Errors
    ///
    /// Fails if the account cannot be stored, for example because `name` is in use.
    pub async fn create(pool: &PgPool, name: &str, role: InstanceRole) -> anyhow::Result<Self> {
        let id = UserId::new();
        let email = format!("{}@example.org", name.to_lowercase());
        sqlx::query(
            "INSERT INTO users (id, email, display_name, instance_role) VALUES ($1, $2, $3, $4)",
        )
        .bind(id.0)
        .bind(&email)
        .bind(name)
        .bind(role.as_str())
        .execute(pool)
        .await?;

        let session = SessionId::new();
        let session_token = hex::encode(random_bytes(session.0));
        sqlx::query(
            "INSERT INTO sessions (id, user_id, token_sha256, expires_at)
             VALUES ($1, $2, $3, now() + interval '180 days')",
        )
        .bind(session.0)
        .bind(id.0)
        .bind(stored_hash(&session_token))
        .execute(pool)
        .await?;
        Ok(Self {
            id,
            email,
            session,
            session_token,
        })
    }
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
