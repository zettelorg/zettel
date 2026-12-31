//! Which secret keys the things in this database were sealed with. The keys are not here, and nothing here can seal or open:
//! that is for the server, which also says what has become of each thing (`crates/server/src/sealing.rs`).
//!
//! A server says at its start which key is the present one. The one before it is then one from before, and there may be
//! something under it until a server has looked at everything. **That nothing is left is written down last**, in a
//! transaction that waits for the other machines of Postgres, so whoever takes the old key away after it loses nothing.

use std::fmt;

use crate::once::Unnamed;
use crate::{Db, DbError};

/// Tells one secret key from another. It is made from the key, and the key cannot be made from it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KeyId([u8; Self::BYTES]);

impl KeyId {
    pub const BYTES: usize = 32;

    /// For the vault of the server, which alone has the keys.
    #[must_use]
    pub const fn new(id: [u8; Self::BYTES]) -> Self {
        Self(id)
    }
}

/// Not needed in a log, and whoever reads one could try keys against it.
impl fmt::Debug for KeyId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("KeyId(..)")
    }
}

/// What a key is to this database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyUse {
    /// Everything new is sealed with it.
    Present,
    /// Another one has taken its place, and there may be something that is still sealed with it.
    Before,
    /// The same, and a server has seen that nothing is.
    Over,
}

/// Of which keys from before nothing is left.
#[derive(Debug, Clone, Copy)]
pub enum Emptied<'a> {
    /// There was nothing that the present key does not open.
    All,
    /// There was something that opens with no key that the server has, so only of those that it has tried.
    These(&'a [KeyId]),
}

impl Db {
    /// Every key that a server has said it uses.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn secret_keys(&self) -> Result<Vec<(KeyId, KeyUse)>, DbError> {
        let rows: Vec<(Vec<u8>, bool, bool)> = sqlx::query_as(
            "SELECT id, is_present, nothing_left_at IS NOT NULL FROM secret_keys ORDER BY first_used_at, id",
        )
        .fetch_all(&self.pool)
        .await?;
        let keys = rows.into_iter().map(|(id, is_present, is_over)| {
            let id = <[u8; KeyId::BYTES]>::try_from(id);
            let id = id.map_err(|other| {
                DbError::Internal(anyhow::anyhow!("a key id of {} bytes", other.len()))
            })?;
            let is = match (is_present, is_over) {
                (true, _) => KeyUse::Present,
                (false, false) => KeyUse::Before,
                (false, true) => KeyUse::Over,
            };
            Ok((KeyId(id), is))
        });
        keys.collect()
    }

    /// From now on everything new is sealed with `present`. The key that was the present one, and those of `before` that
    /// nobody has heard of, are keys from before. Changes nothing if all of that is so already.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn use_secret_key(&self, present: KeyId, before: &[KeyId]) -> Result<(), DbError> {
        let known = self.secret_keys().await?;
        let is_new = |key: &KeyId| known.iter().all(|(known, _)| known != key);
        if known.contains(&(present, KeyUse::Present)) && !before.iter().any(is_new) {
            return Ok(());
        }
        let before: Vec<Vec<u8>> = before.iter().map(|key| key.0.to_vec()).collect();
        let mut tx = self.write(Unnamed::Machine).await?;
        // One server starts at a time. Should there be two after all, the second one finds what the first has written.
        sqlx::query("LOCK TABLE secret_keys IN SHARE ROW EXCLUSIVE MODE")
            .execute(tx.conn())
            .await?;
        sqlx::query(
            "UPDATE secret_keys SET is_present = FALSE, nothing_left_at = NULL WHERE is_present AND id <> $1",
        )
        .bind(present.0.to_vec())
        .execute(tx.conn())
        .await?;
        sqlx::query(
            "INSERT INTO secret_keys (id, is_present) VALUES ($1, TRUE)
             ON CONFLICT (id) DO UPDATE SET is_present = TRUE, nothing_left_at = NULL",
        )
        .bind(present.0.to_vec())
        .execute(tx.conn())
        .await?;
        sqlx::query(
            "INSERT INTO secret_keys (id, is_present) SELECT DISTINCT id, FALSE FROM unnest($1::bytea[]) AS id
             ON CONFLICT (id) DO NOTHING",
        )
        .bind(before)
        .execute(tx.conn())
        .await?;
        tx.commit().await
    }

    /// Writes down that nothing is sealed with these keys from before any more. Nothing is written if `present` is not the
    /// present key by now: another server has gone on with another one.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn nothing_is_left_under(
        &self,
        present: KeyId,
        keys: Emptied<'_>,
    ) -> Result<(), DbError> {
        let these: Option<Vec<Vec<u8>>> = match keys {
            Emptied::All => None,
            Emptied::These(keys) => Some(keys.iter().map(|key| key.0.to_vec()).collect()),
        };
        let mut tx = self.write(Unnamed::Machine).await?;
        sqlx::query(
            "UPDATE secret_keys SET nothing_left_at = now()
              WHERE NOT is_present AND nothing_left_at IS NULL AND ($2::bytea[] IS NULL OR id = ANY($2))
                AND EXISTS (SELECT 1 FROM secret_keys p WHERE p.is_present AND p.id = $1)",
        )
        .bind(present.0.to_vec())
        .bind(these)
        .execute(tx.conn())
        .await?;
        tx.commit().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_id_of_a_key_is_in_no_log() {
        assert_eq!(format!("{:?}", KeyId::new([7; 32])), "KeyId(..)");
    }
}
