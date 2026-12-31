//! Whether anything is still sealed with a key from before (`ZETTEL_SECRET_KEY_BEFORE`), so that an admin knows when that
//! variable can go. A running server seals it all again by itself: see `sealing.rs`.

use zettel_db::DbError;

use super::{Look, News, readable};
use crate::sealing::SealedWalk;
use crate::vault::{SecretKeys, Tried, Vault};

/// What is left under a key from before, in the whole database.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UnderAnOldKey {
    /// No such key is set, or somebody asked about one workspace alone, or a part of the disk cannot be read.
    #[default]
    NotAsked,
    Left(u64),
}

impl<F: FnMut(News)> Look<'_, F> {
    pub(super) async fn at_old_keys(&mut self, keys: &SecretKeys) -> Result<(), DbError> {
        let vault = Vault::new(keys);
        let mut left = 0;
        let mut walk = SealedWalk::begin();
        loop {
            // A table that cannot be read is named already, and nobody can say what is in it.
            let Some(part) = readable(walk.next(self.db).await)? else {
                return Ok(());
            };
            let Some(part) = part else { break };
            let tried = part.iter().filter_map(|thing| thing.tried(&vault));
            left += tried
                .filter(|tried| matches!(tried, Tried::Before { .. }))
                .count() as u64;
        }
        self.found.under_an_old_key = UnderAnOldKey::Left(left);
        Ok(())
    }
}
