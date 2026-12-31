//! The keys of connections to providers: whether the secret key of the server still opens each of them.
//!
//! A key is sealed with `ZETTEL_SECRET_KEY`, which is in no backup of the database. A backup that is put back where
//! another secret key is set has keys that nobody can open: no text is lost by that, and each has to be entered again.

use zettel_db::DbError;

use super::{Look, News, Sealed, readable};
use crate::assistant::opens;
use crate::vault::SecretKeys;

impl<F: FnMut(News)> Look<'_, F> {
    pub(super) async fn at_keys(&mut self, secret_key: Option<&SecretKeys>) -> Result<(), DbError> {
        // A table that cannot be read is named already.
        let stored = readable(self.db.sealed_ai_keys().await)?.unwrap_or_default();
        let count = stored.len() as u64;
        let damaged = secret_key.map(|secret_key| {
            let mut damaged = 0;
            for key in stored.iter().filter(|key| !opens(secret_key, key)) {
                damaged += 1;
                let connection = key.connection;
                (self.tell)(News::DamagedKey { connection });
            }
            damaged
        });
        self.found.keys = Sealed::found(count, damaged);
        Ok(())
    }
}
