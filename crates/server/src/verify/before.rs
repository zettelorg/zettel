//! What the sign-in provider is asked with about people, and whether anything of all kinds is still sealed with a key from before
//! (`ZETTEL_SECRET_KEY_BEFORE`), so that an admin knows when that variable can go. A running server seals it all again by
//! itself: see `sealing.rs`.

use zettel_db::DbError;

use super::{Look, News, Sealed, readable};
use crate::sealing::{SealedThing, SealedWalk, can_go};
use crate::vault::{SecretKeys, Tried, Vault};

/// What is left under a key from before, in the whole database.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UnderAnOldKey {
    /// No such key is set, or somebody asked about one workspace alone, or a part of the disk cannot be read.
    #[default]
    NotAsked,
    /// So much opens with one of them.
    Left(u64),
    /// Nothing does, and so much opens with no key at all: another one is missing, or this one is wrong.
    Unclear { closed: u64 },
    /// Nothing does, and none is missing.
    CanGo,
}

/// How many things there are, by what opens them.
#[derive(Default)]
struct Count {
    tokens: u64,
    closed_tokens: u64,
    closed: u64,
    before: u64,
}

impl<F: FnMut(News)> Look<'_, F> {
    pub(super) async fn at_tokens_and_old_keys(
        &mut self,
        keys: Option<&SecretKeys>,
    ) -> Result<(), DbError> {
        let vault = keys.map(Vault::new);
        let mut count = Count::default();
        let mut walk = SealedWalk::begin();
        loop {
            // A table that cannot be read is named already, and nobody can say what is in it.
            let Some(part) = readable(walk.next(self.db).await)? else {
                return Ok(());
            };
            let Some(part) = part else { break };
            for thing in &part {
                let is_token = u64::from(matches!(thing, SealedThing::Token(_)));
                count.tokens += is_token;
                match vault.as_ref().and_then(|vault| thing.tried(vault)) {
                    Some(Tried::Closed) => {
                        count.closed += 1;
                        count.closed_tokens += is_token;
                    }
                    Some(Tried::Before { .. }) => count.before += 1,
                    Some(Tried::Present(_)) | None => {}
                }
            }
        }
        let closed = vault.as_ref().map(|_| count.closed_tokens);
        self.found.tokens = Sealed::found(count.tokens, closed);
        if keys.is_some_and(SecretKeys::have_changed)
            && let Some(vault) = &vault
        {
            self.found.under_an_old_key = self.under_an_old_key(vault, &count).await?;
        }
        Ok(())
    }

    async fn under_an_old_key(
        &self,
        vault: &Vault,
        count: &Count,
    ) -> Result<UnderAnOldKey, DbError> {
        if count.before > 0 {
            return Ok(UnderAnOldKey::Left(count.before));
        }
        let closed = count.closed;
        // Without that table, which is named already, nobody can say which key is missing.
        let Some(known) = readable(self.db.secret_keys().await)? else {
            return Ok(UnderAnOldKey::NotAsked);
        };
        let ids = vault.ids().map_err(DbError::Internal)?;
        Ok(if can_go(&known, (ids.0, &ids.1), closed) {
            UnderAnOldKey::CanGo
        } else {
            UnderAnOldKey::Unclear { closed }
        })
    }
}
