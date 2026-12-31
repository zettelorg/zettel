//! Keys of connections as they are stored: sealed by the server, with a key that is not in the database.

use std::fmt;

use uuid::Uuid;
use zettel_api::{AiAddress, AiConnectionId, AiProvider};

use crate::codec::decode;
use crate::steps::statement;
use crate::{Db, DbError};

/// A key that the server has sealed: a nonce, the ciphertext and its tag. The database stores nothing else of a key,
/// and nothing here can open one. No open key has this type, so a function that takes one cannot be handed the key
/// as somebody typed it.
#[derive(Clone, PartialEq, Eq)]
pub struct SealedKey(Vec<u8>);

impl SealedKey {
    /// For the vault of the server, which is where a key is sealed.
    #[must_use]
    pub fn new(sealed: Vec<u8>) -> Self {
        Self(sealed)
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// Whoever has the secret key of the server can open it, so it is in no log either.
impl fmt::Debug for SealedKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SealedKey(..)")
    }
}

/// A sealed key with all that it was sealed for.
#[derive(Debug, Clone)]
pub struct KeyOfConnection {
    pub connection: AiConnectionId,
    pub provider: AiProvider,
    /// The beginning of the address.
    pub origin: AiAddress,
    pub key: SealedKey,
}

impl Db {
    /// The key of every connection that has one, by the id of the connection. For `zettel verify`, which asks
    /// whether the server can still open them, and has nobody signed in.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn sealed_ai_keys(&self) -> Result<Vec<KeyOfConnection>, DbError> {
        let rows: Vec<(Uuid, String, String, Vec<u8>)> = sqlx::query_as(
            "SELECT id, provider, origin, key_sealed FROM ai_connections
              WHERE key_sealed IS NOT NULL ORDER BY id",
        )
        .fetch_all(&self.pool)
        .await?;
        let keys = rows.into_iter().map(|(id, provider, origin, key)| {
            Ok(KeyOfConnection {
                connection: AiConnectionId(id),
                provider: decode(provider.as_str())?,
                origin: decode(origin)?,
                key: SealedKey::new(key),
            })
        });
        keys.collect()
    }

    /// Stores the same key once more, sealed with another key of the server, where `was` still is and still for the same
    /// provider at the same address. Says whether it was there: an admin may have changed the connection meanwhile.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn store_ai_key_again(
        &self,
        was: &KeyOfConnection,
        now: &SealedKey,
    ) -> Result<bool, DbError> {
        let stored = sqlx::query(
            "UPDATE ai_connections SET key_sealed = $5
              WHERE id = $1 AND provider = $2 AND origin = $3 AND key_sealed = $4",
        )
        .bind(was.connection.0)
        .bind(was.provider.as_str())
        .bind(was.origin.as_str())
        .bind(was.key.as_bytes())
        .bind(now.as_bytes());
        let stored = statement(stored.execute(&self.pool)).await?;
        Ok(stored.rows_affected() == 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sealed_key_is_not_shown() {
        let key = SealedKey::new(b"0123456789".to_vec());
        assert_eq!(format!("{key:?}"), "SealedKey(..)");
        assert_eq!(key.as_bytes(), b"0123456789");
    }
}
