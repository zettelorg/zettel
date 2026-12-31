//! What is sealed, when `ZETTEL_SECRET_KEY` is another one than before.
//!
//! An admin puts the new key into that variable, and the old one into `ZETTEL_SECRET_KEY_BEFORE`. From the first request on
//! everything works: what the old key has sealed opens with it, and what is new is sealed with the new one. In the
//! background the server goes through everything and seals it once more. When nothing is left under the old key it writes that
//! down and says so, and the variable can go.
//!
//! **Nothing is lost on the way.** A sealed thing is written over only by itself ([`Resealed`](crate::vault)), and only
//! where it still is as it was read: whatever somebody changes meanwhile is sealed with the new key already. So this can be
//! killed at any point, and a second server at it does no harm. The next start begins from the front, where whatever is done
//! only has to be opened. What opens with no key is left as it is.
//!
//! What is stored as it is, by a server that had no key, stays so: nobody has asked for more.

use std::time::Duration;

use anyhow::{Result, anyhow, ensure};
use tokio_util::sync::CancellationToken;
use zettel_db::assistant::KeyOfConnection;
use zettel_db::public::StoredAddress;
use zettel_db::sso::{StoredToken, TokenWalk};
use zettel_db::{Db, DbError, Emptied, KeyId, KeyUse, Walk, is_unreadable};

use crate::assistant::vault as provider_keys;
use crate::public::address as addresses;
use crate::sso::tokens;
use crate::vault::{SecretKeys, Tried, Vault};

/// How many are read at once.
const PART: u32 = 500;

/// After the database could not be asked. Each time in a row twice as long.
const FIRST_PAUSE: Duration = Duration::from_secs(1);
const LAST_PAUSE: Duration = Duration::from_secs(60);

/// Something that a server has sealed. Each kind has a variant, so a new one is looked at here or does not compile.
#[derive(Debug)]
pub(crate) enum SealedThing {
    ProviderKey(KeyOfConnection),
    Address(StoredAddress),
    Token(StoredToken),
}

impl SealedThing {
    /// With which key it opens. `None` for an address that is stored as it is.
    pub(crate) fn tried(&self, vault: &Vault) -> Option<Tried> {
        match self {
            Self::ProviderKey(stored) => Some(provider_keys::tried(vault, stored)),
            Self::Address(stored) => addresses::tried(vault, stored),
            Self::Token(stored) => Some(tokens::tried(vault, stored)),
        }
    }

    /// Seals it with the present key, if one from before has sealed it. Says whether it was still there: somebody may have
    /// been faster, with the present key or with taking it away.
    async fn seal_again(&self, vault: &Vault, db: &Db) -> Result<bool> {
        Ok(match self {
            Self::ProviderKey(was) => match provider_keys::seal_again(vault, was)? {
                Some(now) => db.store_ai_key_again(was, &now).await?,
                None => false,
            },
            Self::Address(was) => match addresses::seal_again(vault, was)? {
                Some(now) => db.store_link_address_again(was, &now).await?,
                None => false,
            },
            Self::Token(was) => match tokens::seal_again(vault, was)? {
                Some(now) => db.store_token_again(was, &now).await?,
                None => false,
            },
        })
    }
}

/// The way through everything that is sealed, in parts.
#[derive(Debug)]
pub(crate) enum SealedWalk {
    ProviderKeys,
    Addresses(Walk),
    Tokens(TokenWalk),
}

impl SealedWalk {
    pub(crate) fn begin() -> Self {
        Self::ProviderKeys
    }

    /// The next part, which can be empty. `None` at the end.
    pub(crate) async fn next(&mut self, db: &Db) -> Result<Option<Vec<SealedThing>>, DbError> {
        Ok(match self {
            Self::ProviderKeys => {
                let keys = db.sealed_ai_keys().await?;
                *self = Self::Addresses(Walk::through_all());
                Some(keys.into_iter().map(SealedThing::ProviderKey).collect())
            }
            Self::Addresses(walk) => match db.inspect_link_addresses(walk, PART).await? {
                Some(part) => Some(part.kept.into_iter().map(SealedThing::Address).collect()),
                None => {
                    *self = Self::Tokens(TokenWalk::default());
                    Some(Vec::new())
                }
            },
            Self::Tokens(walk) => {
                let part = db.stored_refresh_tokens(walk, PART).await?;
                part.map(|part| part.into_iter().map(SealedThing::Token).collect())
            }
        })
    }
}

/// What was found on the way through everything.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Count {
    /// Those that opened with a key from before.
    before: u64,
    /// How many of them are sealed with the present one now.
    again: u64,
    /// Those that opened with no key.
    closed: u64,
}

/// What a server has to do in the background, because its key is another one than before.
#[derive(Debug)]
pub struct SealAgain {
    vault: Vault,
    present: KeyId,
    before: Vec<KeyId>,
}

/// Tells the database which key this server seals with, before the first request. Says what there is to seal again.
///
/// # Errors
///
/// Fails if the database cannot be asked, and for a key from before that is none: it opens nothing, and there is something
/// that no other one opens either. Nothing is changed then.
pub async fn settle_secret_keys(db: &Db, keys: Option<&SecretKeys>) -> Result<Option<SealAgain>> {
    let Some(keys) = keys else {
        return Ok(None);
    };
    let vault = Vault::new(keys);
    let (present, before) = vault.ids()?;
    let known = db.secret_keys().await?;
    let is_new = |key: &KeyId| known.iter().all(|(known, _)| known != key);
    let before = if before.iter().any(is_new) {
        require_used(db, &vault, before, is_new).await?
    } else {
        before
    };
    db.use_secret_key(present, &before).await?;
    let known = db.secret_keys().await?;
    if known.iter().any(|(_, is)| *is == KeyUse::Before) {
        return Ok(Some(SealAgain {
            vault,
            present,
            before,
        }));
    }
    if keys.have_changed() {
        say_it_can_go();
    }
    Ok(None)
}

/// Whether each key from before that this database has never heard of opens something. One that does not is a mistake, if
/// there is something that opens with no key: most likely that is what the right one is for. If there is nothing of that
/// kind it is left out of what comes back, because nobody knows whether it ever was a key of this server.
async fn require_used(
    db: &Db,
    vault: &Vault,
    before: Vec<KeyId>,
    is_new: impl Fn(&KeyId) -> bool,
) -> Result<Vec<KeyId>> {
    let mut is_open: Vec<bool> = before.iter().map(is_new).collect();
    let mut closed = 0_u64;
    let mut walk = SealedWalk::begin();
    loop {
        let part = match walk.next(db).await {
            Ok(Some(part)) => part,
            Ok(None) => break,
            // Then nobody can say so. The disk is another matter, and stops nobody from reading what is left.
            Err(error) if is_unreadable(&error) => return Ok(before),
            Err(error) => return Err(error.into()),
        };
        for thing in part {
            match thing.tried(vault) {
                Some(Tried::Before { key, .. }) => {
                    if let Some(open) = is_open.get_mut(key) {
                        *open = false;
                    }
                }
                Some(Tried::Closed) => closed += 1,
                Some(Tried::Present(_)) | None => {}
            }
        }
        if !is_open.contains(&true) {
            return Ok(before);
        }
    }
    if closed > 0 {
        return Err(never_used(&is_open, closed));
    }
    let used = before.into_iter().zip(is_open);
    Ok(used
        .filter(|(_, is_open)| !is_open)
        .map(|(key, _)| key)
        .collect())
}

/// What stops the start: `is_open` says of each key whether it has opened nothing so far.
fn never_used(is_open: &[bool], closed: u64) -> anyhow::Error {
    let first = is_open.iter().position(|is_open| *is_open);
    let which = match (is_open.len(), first) {
        (0 | 1, _) | (_, None) => "is not a key that this server has had".to_owned(),
        (count, Some(at)) => format!(
            "has a key that this server has never had, the {}. of {count}",
            at + 1
        ),
    };
    anyhow!(
        "ZETTEL_SECRET_KEY_BEFORE {which}: it opens nothing here. Of what is sealed in this database, {closed} open with no key \
         that is set. Put the key there that ZETTEL_SECRET_KEY had until now: it is where you keep a copy of the settings, and \
         not in the backup of the database. Nothing was changed. If that key is lost, leave ZETTEL_SECRET_KEY_BEFORE out: \
         Zettel starts without it, and `zettel verify` names what does not open"
    )
}

fn say_it_can_go() {
    tracing::info!(
        "nothing in the database is sealed with a key from before any more: ZETTEL_SECRET_KEY_BEFORE can go. Keep that key as \
         long as you keep backups from before now"
    );
}

/// Seals everything with the present key that one from before has sealed, and ends when nothing is left, or with `stop`.
pub async fn run_sealing(db: Db, again: SealAgain, stop: CancellationToken) {
    let work = async {
        let mut pause = FIRST_PAUSE;
        while let Err(error) = again.all(&db).await {
            tracing::warn!(
                ?error,
                "what an old ZETTEL_SECRET_KEY has sealed is sealed again later"
            );
            tokio::time::sleep(pause).await;
            pause = LAST_PAUSE.min(pause * 2);
        }
    };
    // `None`: it was stopped, and the next start goes on.
    let _: Option<()> = stop.run_until_cancelled(work).await;
}

impl SealAgain {
    async fn all(&self, db: &Db) -> Result<()> {
        let mut sealed = 0;
        // Until there was nothing to do from one end to the other: a token can go from one table to the next while this is
        // between the two.
        let closed = loop {
            let count = self.once(db).await?;
            if count.before == 0 {
                break count.closed;
            }
            sealed += count.again;
            // One may have been changed meanwhile, and not all of them each time.
            ensure!(count.again > 0, "none of {} could be stored", count.before);
        };
        let emptied = match closed {
            0 => Emptied::All,
            // It may be from a key that this server was not given.
            _ => Emptied::These(&self.before),
        };
        db.nothing_is_left_under(self.present, emptied).await?;
        if sealed > 0 {
            tracing::info!(sealed, "sealed again with ZETTEL_SECRET_KEY");
        }
        if closed > 0 {
            tracing::warn!(
                closed,
                "sealed with a key that is not set here, or damaged. `zettel verify` names what does not open. If \
                 ZETTEL_SECRET_KEY is another one than before, put the one from before into ZETTEL_SECRET_KEY_BEFORE"
            );
        }
        if !self.before.is_empty() {
            say_it_can_go();
        }
        Ok(())
    }

    /// From one end to the other.
    async fn once(&self, db: &Db) -> Result<Count> {
        let mut count = Count::default();
        let mut walk = SealedWalk::begin();
        while let Some(part) = walk.next(db).await? {
            for thing in part {
                match thing.tried(&self.vault) {
                    Some(Tried::Before { .. }) => {
                        count.before += 1;
                        count.again += u64::from(thing.seal_again(&self.vault, db).await?);
                    }
                    Some(Tried::Closed) => count.closed += 1,
                    Some(Tried::Present(_)) | None => {}
                }
            }
        }
        Ok(count)
    }
}
