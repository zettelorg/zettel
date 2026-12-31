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
use zettel_db::{Db, DbError, Emptied, KeyId, KeyUse, Others, Walk, is_unreadable};

use crate::assistant::vault as provider_keys;
use crate::public::address as addresses;
use crate::sso::tokens;
use crate::vault::{Sealing, SecretKeys, Tried, Vault};

/// How many are read at once.
const PART: u32 = 500;

/// After the database could not be asked. Each time in a row twice as long.
const FIRST_PAUSE: Duration = Duration::from_secs(1);
const LAST_PAUSE: Duration = Duration::from_secs(60);

/// Something that a server has sealed.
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

/// The way through everything that is sealed, in parts: one kind of [`Sealing`] after the other.
#[derive(Debug)]
pub(crate) enum SealedWalk {
    ProviderKeys,
    Addresses(Walk),
    Tokens(TokenWalk),
    End,
}

/// What comes after a kind. A new kind does not compile until it has its place here and in [`SealedWalk::through`]. Which
/// columns there are, a test of the schema lists (`crates/db/tests/catalog/sealed.rs`).
fn after(sealing: Sealing) -> Option<Sealing> {
    match sealing {
        Sealing::ProviderKeys => Some(Sealing::LinkAddresses),
        Sealing::LinkAddresses => Some(Sealing::RefreshTokens),
        Sealing::RefreshTokens => None,
    }
}

impl SealedWalk {
    pub(crate) fn begin() -> Self {
        Self::through(Sealing::ProviderKeys)
    }

    fn through(sealing: Sealing) -> Self {
        match sealing {
            Sealing::ProviderKeys => Self::ProviderKeys,
            Sealing::LinkAddresses => Self::Addresses(Walk::through_all()),
            Sealing::RefreshTokens => Self::Tokens(TokenWalk::default()),
        }
    }

    fn go_on_after(&mut self, sealing: Sealing) {
        *self = after(sealing).map_or(Self::End, Self::through);
    }

    /// The next part, which can be empty. `None` at the end.
    pub(crate) async fn next(&mut self, db: &Db) -> Result<Option<Vec<SealedThing>>, DbError> {
        Ok(Some(match self {
            Self::ProviderKeys => {
                let keys = db.sealed_ai_keys().await?;
                self.go_on_after(Sealing::ProviderKeys);
                keys.into_iter().map(SealedThing::ProviderKey).collect()
            }
            Self::Addresses(walk) => match db.inspect_link_addresses(walk, PART).await? {
                Some(part) => part.kept.into_iter().map(SealedThing::Address).collect(),
                None => {
                    self.go_on_after(Sealing::LinkAddresses);
                    Vec::new()
                }
            },
            Self::Tokens(walk) => match db.stored_refresh_tokens(walk, PART).await? {
                Some(part) => part.into_iter().map(SealedThing::Token).collect(),
                None => {
                    self.go_on_after(Sealing::RefreshTokens);
                    Vec::new()
                }
            },
            Self::End => return Ok(None),
        }))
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

/// What a server has to do in the background.
#[derive(Debug)]
pub struct SealAgain {
    vault: Vault,
    present: KeyId,
    before: Vec<KeyId>,
    /// Whether `ZETTEL_SECRET_KEY_BEFORE` is set.
    has_named: bool,
}

/// Tells the database which key this server seals with, before the first request. Says what there is to look at: with a key
/// from before in the settings it is everything, at each start, because a server that did not know yet that another one has
/// taken over can have sealed something with its old key in the last moment.
///
/// # Errors
///
/// Fails if the database cannot be asked. Also if there are keys from before in the settings, something opens with no key, and
/// one of those keys has never opened anything, or one is missing among them. Nothing is changed then. With no key from before
/// in the settings the server starts all the same, or one that has lost a key could never start.
pub async fn settle_secret_keys(db: &Db, keys: Option<&SecretKeys>) -> Result<Option<SealAgain>> {
    let Some(keys) = keys else {
        return Ok(None);
    };
    let vault = Vault::new(keys);
    let (present, before) = vault.ids()?;
    let known = db.secret_keys().await?;
    let has_named = keys.have_changed();
    let before = if has_named {
        require_right(db, &vault, (present, before), &known).await?
    } else {
        before
    };
    let others = if has_named {
        Others::Named(&before)
    } else {
        Others::Unnamed
    };
    db.use_secret_key(present, others).await?;
    db.try_closed_tokens_again().await?;
    // The first server that writes keys down does not know which one there was before.
    let is_first = known.is_empty();
    let has_work = has_named || is_first || is_any_unsettled(&db.secret_keys().await?);
    Ok(has_work.then_some(SealAgain {
        vault,
        present,
        before,
        has_named,
    }))
}

/// Whether there is a key from before under which there can be something.
fn is_any_unsettled(known: &[(KeyId, KeyUse)]) -> bool {
    known.iter().any(|(_, is)| match is {
        KeyUse::Before | KeyUse::Missing => true,
        KeyUse::Present | KeyUse::Over => false,
    })
}

/// Whether the keys from before that are in the settings are of no use any more, when nothing opened with one of them and
/// `closed` things with none. If something is closed, that takes a database that knows them all and misses no other one.
pub(crate) fn can_go(
    known: &[(KeyId, KeyUse)],
    (present, before): (KeyId, &[KeyId]),
    closed: u64,
) -> bool {
    let is_known = |key: &KeyId| known.iter().any(|(known, _)| known == key);
    let is_there = |key: &KeyId| *key == present || before.contains(key);
    let misses_none = known
        .iter()
        .all(|(key, is)| *is == KeyUse::Over || is_there(key));
    closed == 0 || before.iter().all(is_known) && misses_none
}

/// Why a server does not start, when something opens with no key and there are keys from before in its settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Blame {
    /// This one of them, by its place, has opened nothing, and the database has never heard of it.
    Unused { place: usize, of: usize },
    /// The database knows of a key that is not among them, and that no server has started without so far.
    Unnamed,
}

/// Looks at everything if one of the keys may be wrong or missing, and gives back those from before that are keys of this
/// server for sure.
async fn require_right(
    db: &Db,
    vault: &Vault,
    (present, before): (KeyId, Vec<KeyId>),
    known: &[(KeyId, KeyUse)],
) -> Result<Vec<KeyId>> {
    let is_unnamed = known.iter().any(|(key, is)| {
        matches!(is, KeyUse::Present | KeyUse::Before) && *key != present && !before.contains(key)
    });
    let is_new = |key: &KeyId| known.iter().all(|(known, _)| known != key);
    let mut is_unused: Vec<bool> = before.iter().map(is_new).collect();
    if !is_unnamed && !is_unused.contains(&true) {
        return Ok(before);
    }
    let Some(closed) = try_all(db, vault, &mut is_unused).await? else {
        return Ok(before);
    };
    let unused = is_unused.iter().position(|is_unused| *is_unused);
    let blame = match unused {
        Some(place) => Some(Blame::Unused {
            place,
            of: before.len(),
        }),
        None => is_unnamed.then_some(Blame::Unnamed),
    };
    if let Some(blame) = blame.filter(|_| closed > 0) {
        return Err(blame.words(closed));
    }
    let used = before.into_iter().zip(is_unused);
    Ok(used
        .filter(|(_, is_unused)| !is_unused)
        .map(|(key, _)| key)
        .collect())
}

/// Tries every key at everything. How much opens with none; a key that opens something is not unused. `None` if a part of the
/// disk cannot be read: then nobody can say, and that is another matter, which keeps nobody from reading what is left.
async fn try_all(db: &Db, vault: &Vault, is_unused: &mut [bool]) -> Result<Option<u64>> {
    let mut closed = 0;
    let mut walk = SealedWalk::begin();
    loop {
        let part = match walk.next(db).await {
            Ok(Some(part)) => part,
            Ok(None) => return Ok(Some(closed)),
            Err(error) if is_unreadable(&error) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        for thing in part {
            match thing.tried(vault) {
                Some(Tried::Before { key, .. }) => {
                    if let Some(is_unused) = is_unused.get_mut(key) {
                        *is_unused = false;
                    }
                }
                Some(Tried::Closed) => closed += 1,
                Some(Tried::Present(_)) | None => {}
            }
        }
    }
}

impl Blame {
    fn words(self, closed: u64) -> anyhow::Error {
        let what = match self {
            Self::Unused { place: _, of: 1 } => {
                "opens nothing here: either this server has never had that key, or it has sealed nothing with it".to_owned()
            }
            Self::Unused { place, of } => format!(
                "has a key that opens nothing here, the {}. of {of}: either this server has never had it, or it has sealed \
                 nothing with it",
                place + 1
            ),
            Self::Unnamed => "lacks a key that this server has had".to_owned(),
        };
        let then = match self {
            Self::Unused { .. } => {
                "Put the key there that ZETTEL_SECRET_KEY had until now: it is where you keep a copy of the settings, and not in \
                 the backup of the database. If it is that key already, or if that one is lost, leave ZETTEL_SECRET_KEY_BEFORE \
                 out: Zettel starts without it"
            }
            Self::Unnamed => {
                "Add the key that ZETTEL_SECRET_KEY had until now, and those before it that you have, with a space between them. \
                 If one is lost, start Zettel once without ZETTEL_SECRET_KEY_BEFORE, and then with it again"
            }
        };
        anyhow!(
            "ZETTEL_SECRET_KEY_BEFORE {what}. Of what is sealed in this database, {closed} open with no key that is set. {then}. \
             Nothing was changed, and `zettel verify` names what does not open"
        )
    }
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
        if self.has_named {
            self.say_whether_they_can_go(db, closed).await?;
        }
        Ok(())
    }

    async fn say_whether_they_can_go(&self, db: &Db, closed: u64) -> Result<()> {
        let known = db.secret_keys().await?;
        if can_go(&known, (self.present, &self.before), closed) {
            tracing::info!(
                "nothing in the database is sealed with a key from before any more: ZETTEL_SECRET_KEY_BEFORE can go. Keep that \
                 key as long as you keep backups from before now"
            );
        } else {
            tracing::warn!(
                "nothing opens with a key of ZETTEL_SECRET_KEY_BEFORE any more, and this server has had yet another one: add it \
                 there if you have it"
            );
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
