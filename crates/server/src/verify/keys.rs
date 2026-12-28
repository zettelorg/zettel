//! The keys of connections to providers: whether the secret key of the server still opens each of them.
//!
//! A key is sealed with `ZETTEL_SECRET_KEY`, which is in no backup of the database. A backup that is put back where
//! another secret key is set has keys that nobody can open: no text is lost by that, and each has to be entered again.

use zettel_db::DbError;

use super::{Keys, Look, News, readable};
use crate::assistant::{SecretKey, opens};

impl<F: FnMut(News)> Look<'_, F> {
    pub(super) async fn at_keys(&mut self, secret_key: Option<&SecretKey>) -> Result<(), DbError> {
        // A table that cannot be read is named already.
        let stored = readable(self.db.sealed_ai_keys().await)?.unwrap_or_default();
        let count = stored.len() as u64;
        self.found.keys = match secret_key {
            _ if stored.is_empty() => Keys::None,
            None => Keys::NotLookedAt { stored: count },
            Some(secret_key) => {
                let mut damaged = 0;
                for key in stored.iter().filter(|key| !opens(secret_key, key)) {
                    damaged += 1;
                    let connection = key.connection;
                    (self.tell)(News::DamagedKey { connection });
                }
                Keys::Looked {
                    stored: count,
                    damaged,
                }
            }
        };
        Ok(())
    }
}
