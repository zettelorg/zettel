//! What the server has to be able to read again, at rest: sealed with a key that is not in the database.
//!
//! Whoever has a copy of the database alone, such as a backup, can open nothing of it. Each kind of thing is
//! sealed with a key of its own, made from `ZETTEL_SECRET_KEY`, and bound to what it belongs to, so that nothing
//! opens as another kind, or in another row.

use std::fmt;

use anyhow::{Context as _, anyhow, ensure};
use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::hkdf::{HKDF_SHA256, Prk, Salt};
use zettel_db::KeyId;

use crate::Redacted;
use crate::auth::random_bytes;

/// One key of the server, as an admin has written it down.
#[derive(Debug, Clone)]
pub struct SecretKey(Redacted<[u8; 32]>);

impl PartialEq for SecretKey {
    fn eq(&self, other: &Self) -> bool {
        self.0.expose() == other.0.expose()
    }
}

impl SecretKey {
    /// Reads 64 hexadecimal digits.
    ///
    /// # Errors
    ///
    /// Fails for anything else, without repeating it.
    pub fn parse(name: &str, raw: &str) -> anyhow::Result<Self> {
        let mut bytes = [0; 32];
        hex::decode_to_slice(raw.trim(), &mut bytes).map_err(|_error| {
            anyhow!("{name} must be 64 hexadecimal digits. Make one with `openssl rand -hex 32`")
        })?;
        Ok(Self(Redacted::new(bytes)))
    }
}

/// `ZETTEL_SECRET_KEY`, which seals what the server has to be able to read again, and the keys that were in its place before
/// (`ZETTEL_SECRET_KEY_BEFORE`), which only open.
#[derive(Debug, Clone)]
pub struct SecretKeys {
    present: SecretKey,
    before: Vec<SecretKey>,
}

impl From<SecretKey> for SecretKeys {
    fn from(present: SecretKey) -> Self {
        let before = Vec::new();
        Self { present, before }
    }
}

impl SecretKeys {
    /// The same key among those that were used before. `None` if the present one is among them.
    #[must_use]
    pub fn after(self, keys: Vec<SecretKey>) -> Option<Self> {
        let mut before = Vec::new();
        for key in keys {
            if !before.contains(&key) {
                before.push(key);
            }
        }
        let present = self.present;
        (!before.contains(&present)).then_some(Self { present, before })
    }

    /// Whether there are keys from before.
    #[must_use]
    pub fn have_changed(&self) -> bool {
        !self.before.is_empty()
    }
}

/// What is sealed. The secret key itself seals nothing: each kind has a key that is made from it, so what was
/// sealed as one opens as no other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sealing {
    /// The keys of connections to providers of language models.
    ProviderKeys,
    /// The secrets in the addresses of public links.
    LinkAddresses,
    /// What the sign-in provider is asked with about people again.
    RefreshTokens,
}

impl Sealing {
    /// What its key is made with. It is stored nowhere, and never changes: what is sealed would not open.
    fn label(self) -> &'static [u8] {
        match self {
            Self::ProviderKeys => b"keys of the assistant's connections",
            Self::LinkAddresses => b"addresses of public links",
            Self::RefreshTokens => b"refresh tokens of the sign-in provider",
        }
    }
}

/// What the server has to seal and to open with.
pub(crate) struct Vault {
    present: Prk,
    /// Whatever is sealed with one of these opens as ever, and is sealed again soon.
    before: Vec<Prk>,
}

/// A sealed thing that was tried with every key there is. So whoever has opened it knows with which one.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Tried {
    /// It opens with the present key, and this is in it.
    Present(Vec<u8>),
    /// It opens with a key from before, and is to be sealed again. Which one, by its place among them.
    Before { key: usize, text: Vec<u8> },
    /// It was sealed with yet another key, as another kind, bound to something else, or is damaged.
    Closed,
}

impl Tried {
    pub(crate) fn text(self) -> Option<Vec<u8>> {
        match self {
            Self::Present(text) | Self::Before { text, .. } => Some(text),
            Self::Closed => None,
        }
    }
}

impl fmt::Debug for Tried {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Present(_) => "Present(..)",
            Self::Before { .. } => "Before(..)",
            Self::Closed => "Closed",
        })
    }
}

/// What a key from before had sealed, sealed with the present one. **Only [`Vault::seal_again`] makes one**, of a thing that
/// opened, and has opened this once more: so nothing that somebody cannot read takes the place of something that they could.
pub(crate) struct Resealed(Vec<u8>);

impl Resealed {
    pub(crate) fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

/// What the ids of keys are made with.
const ID: &[u8] = b"which key this is";

fn id(key: &Prk) -> anyhow::Result<KeyId> {
    let mut id = [0; KeyId::BYTES];
    let made = key.expand(&[ID], HKDF_SHA256);
    made.and_then(|made| made.fill(&mut id))
        .map_err(|_unspecified| anyhow!("a key has no id"))?;
    Ok(KeyId::new(id))
}

fn sealing_key(secret: &Prk, sealing: Sealing) -> Option<LessSafeKey> {
    let label = [sealing.label()];
    let key = secret.expand(&label, &CHACHA20_POLY1305).ok()?;
    Some(LessSafeKey::new(UnboundKey::from(key)))
}

fn open_with(secret: &Prk, sealing: Sealing, sealed: &[u8], bound_to: &[u8]) -> Option<Vec<u8>> {
    let (nonce, text) = sealed.split_at_checked(NONCE_LEN)?;
    let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
    let mut text = text.to_vec();
    let key = sealing_key(secret, sealing)?;
    let opened = key
        .open_in_place(nonce, Aad::from(bound_to), &mut text)
        .ok()?;
    Some(opened.to_vec())
}

impl fmt::Debug for Vault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Vault(..)")
    }
}

/// What sealing adds to a text: the nonce before it and the tag behind it.
#[cfg(test)]
pub(crate) const SEAL_BYTES: usize = NONCE_LEN + 16;

impl Vault {
    pub(crate) fn new(keys: &SecretKeys) -> Self {
        let salt = Salt::new(HKDF_SHA256, b"zettel");
        let extract = |SecretKey(secret): &SecretKey| salt.extract(secret.expose());
        Self {
            present: extract(&keys.present),
            before: keys.before.iter().map(extract).collect(),
        }
    }

    /// What the database knows the present key by, and those from before in their order.
    pub(crate) fn ids(&self) -> anyhow::Result<(KeyId, Vec<KeyId>)> {
        let before = self.before.iter().map(id).collect::<anyhow::Result<_>>()?;
        Ok((id(&self.present)?, before))
    }

    /// With the present key. `nonce || ciphertext || tag`. It opens only with what it is `bound_to`.
    pub(crate) fn seal(
        &self,
        sealing: Sealing,
        text: &[u8],
        bound_to: &[u8],
    ) -> anyhow::Result<Vec<u8>> {
        let random = random_bytes().context("no random bytes")?;
        let nonce: [u8; NONCE_LEN] = std::array::from_fn(|at| random[at]);
        let mut text = text.to_vec();
        // So few are ever sealed that a random nonce does not come twice.
        let once = Nonce::assume_unique_for_key(nonce);
        let sealed = sealing_key(&self.present, sealing).and_then(|key| {
            key.seal_in_place_append_tag(once, Aad::from(bound_to), &mut text)
                .ok()
        });
        sealed.context("it could not be sealed")?;
        Ok([&nonce[..], &text].concat())
    }

    /// `None` if it was sealed with a key that is not here, as another kind, or bound to something else.
    pub(crate) fn open(&self, sealing: Sealing, sealed: &[u8], bound_to: &[u8]) -> Option<Vec<u8>> {
        self.try_open(sealing, sealed, bound_to).text()
    }

    /// The same for whoever has to know with which key.
    pub(crate) fn try_open(&self, sealing: Sealing, sealed: &[u8], bound_to: &[u8]) -> Tried {
        if let Some(text) = open_with(&self.present, sealing, sealed, bound_to) {
            return Tried::Present(text);
        }
        let mut before = self.before.iter().enumerate();
        let opened = before.find_map(|(key, secret)| {
            let text = open_with(secret, sealing, sealed, bound_to)?;
            Some(Tried::Before { key, text })
        });
        opened.unwrap_or(Tried::Closed)
    }

    /// Seals what a key from before has sealed with the present one. `None` for everything else: it stays as it is.
    pub(crate) fn seal_again(
        &self,
        sealing: Sealing,
        sealed: &[u8],
        bound_to: &[u8],
    ) -> anyhow::Result<Option<Resealed>> {
        let Tried::Before { text, .. } = self.try_open(sealing, sealed, bound_to) else {
            return Ok(None);
        };
        let again = self.seal(sealing, &text, bound_to)?;
        let opens = self.try_open(sealing, &again, bound_to) == Tried::Present(text);
        ensure!(opens, "what was sealed again does not open");
        Ok(Some(Resealed(again)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(digits: &str) -> SecretKey {
        SecretKey::parse("ZETTEL_SECRET_KEY", &digits.repeat(32)).unwrap()
    }

    fn vault(digits: &str) -> Vault {
        Vault::new(&key(digits).into())
    }

    /// With keys from before.
    fn vault_after(digits: &str, before: &[&str]) -> Vault {
        let before = before.iter().map(|digits| key(digits)).collect();
        Vault::new(&SecretKeys::from(key(digits)).after(before).unwrap())
    }

    #[test]
    fn a_sealed_thing_knows_whether_it_is_under_the_present_key() {
        let kind = Sealing::RefreshTokens;
        let (text, here) = (b"a made-up token".as_slice(), b"somebody".as_slice());
        let vault_now = vault_after("cd", &["aa", "ab"]);
        let sealed = |by: &Vault| by.seal(kind, text, here).unwrap();
        let (old, new) = (sealed(&vault("ab")), sealed(&vault_now));
        let tried = |sealed: &[u8]| vault_now.try_open(kind, sealed, here);
        assert!(
            tried(&old)
                == Tried::Before {
                    key: 1,
                    text: text.to_vec()
                }
        );
        assert!(tried(&new) == Tried::Present(text.to_vec()));
        assert!(tried(&sealed(&vault("ee"))) == Tried::Closed);
        assert_eq!(vault_now.open(kind, &old, here).as_deref(), Some(text));
        // What is new is sealed with the present key alone.
        assert_eq!(vault("cd").open(kind, &new, here).as_deref(), Some(text));
        assert_eq!(vault("ab").open(kind, &new, here), None);
        for shown in [tried(&old), tried(&new)] {
            assert!(!format!("{shown:?}").contains("97"), "{shown:?}");
        }
    }

    /// So nothing is lost, and nothing that does not open is written over.
    #[test]
    fn only_what_a_key_from_before_opens_is_sealed_again() {
        let kind = Sealing::LinkAddresses;
        let vault_now = vault_after("cd", &["ab"]);
        let again = |sealed: &[u8], kind, bound_to: &[u8]| {
            let again = vault_now.seal_again(kind, sealed, bound_to).unwrap();
            again.map(Resealed::into_bytes)
        };
        let old = vault("ab").seal(kind, b"an address", b"here").unwrap();
        let new = again(&old, kind, b"here").unwrap();
        let opened = vault("cd").open(kind, &new, b"here");
        assert_eq!(opened.as_deref(), Some(&b"an address"[..]));
        assert_eq!(new.len(), old.len());
        // Nor is anything sealed twice.
        assert!(again(&new, kind, b"here").is_none());
        assert!(again(&old, Sealing::ProviderKeys, b"here").is_none());
        assert!(again(&old, kind, b"there").is_none());
        let lost = vault("ee").seal(kind, b"an address", b"here").unwrap();
        assert!(again(&lost, kind, b"here").is_none());
        for at in 0..old.len() {
            let mut damaged = old.clone();
            damaged[at] ^= 1;
            assert!(again(&damaged, kind, b"here").is_none(), "byte {at}");
            assert!(again(&old[..at], kind, b"here").is_none(), "{at} bytes");
        }
    }

    #[test]
    fn a_key_has_an_id_that_is_the_same_each_time_and_is_not_the_key() {
        let (present, before) = vault_after("cd", &["ab", "aa"]).ids().unwrap();
        assert_eq!(vault("cd").ids().unwrap(), (present, Vec::new()));
        assert_eq!(vault("ab").ids().unwrap().0, before[0]);
        assert!(present != before[0] && before[0] != before[1]);
        assert_ne!(present, KeyId::new([0xcd; 32]));
        // Written out, because it is stored: another one would make every key one that nobody has heard of.
        let secret = Salt::new(HKDF_SHA256, b"zettel").extract(&[0xcd; 32]);
        let mut id = [0; 32];
        let made = secret.expand(&[b"which key this is"], HKDF_SHA256);
        made.unwrap().fill(&mut id).unwrap();
        assert_eq!(present, KeyId::new(id));
    }

    #[test]
    fn the_present_key_is_not_one_from_before() {
        let keys = || SecretKeys::from(key("ab"));
        assert!(keys().after(vec![key("cd"), key("ab")]).is_none());
        assert!(!keys().have_changed());
        let after = keys().after(vec![key("cd"), key("cd")]).unwrap();
        assert!(after.have_changed() && after.before.len() == 1);
        assert!(!format!("{after:?}").contains("205"), "{after:?}");
    }

    #[test]
    fn what_is_sealed_opens_as_its_kind_for_what_it_is_bound_to_and_nothing_else() {
        let ours = vault("ab");
        let text = b"0123456789abcdef";
        let sealed = ours.seal(Sealing::LinkAddresses, text, b"here").unwrap();
        assert_eq!(sealed.len(), text.len() + SEAL_BYTES);
        assert!(!sealed.windows(4).any(|part| part == b"0123"));
        let open = |vault: &Vault, sealing, bound_to| vault.open(sealing, &sealed, bound_to);
        assert_eq!(
            open(&ours, Sealing::LinkAddresses, b"here").as_deref(),
            Some(&text[..])
        );
        assert_eq!(open(&ours, Sealing::ProviderKeys, b"here"), None);
        assert_eq!(open(&ours, Sealing::LinkAddresses, b"there"), None);
        assert_eq!(open(&vault("ac"), Sealing::LinkAddresses, b"here"), None);
        assert_ne!(
            sealed,
            ours.seal(Sealing::LinkAddresses, text, b"here").unwrap()
        );
    }

    /// The keys of providers were sealed before there was a second kind. This seals one as that server did, with
    /// every name written out here, so a change to a label, to the salt or to the order of the bytes fails here
    /// and not on a server whose keys do not open any more.
    #[test]
    fn a_key_of_a_provider_that_an_older_server_sealed_still_opens() {
        let secret = [0xab; 32];
        let older = Salt::new(HKDF_SHA256, b"zettel").extract(&secret);
        let label: &[&[u8]] = &[b"keys of the assistant's connections"];
        let key = older.expand(label, &CHACHA20_POLY1305).unwrap();
        let key = LessSafeKey::new(UnboundKey::from(key));
        let nonce = [7; NONCE_LEN];
        let mut text = b"a made-up key".to_vec();
        let once = Nonce::assume_unique_for_key(nonce);
        key.seal_in_place_append_tag(once, Aad::from(b"here"), &mut text)
            .unwrap();
        let sealed = [&nonce[..], &text].concat();
        let opened = vault("ab").open(Sealing::ProviderKeys, &sealed, b"here");
        assert_eq!(opened.as_deref(), Some(&b"a made-up key"[..]));
        assert_eq!(
            vault("ab").open(Sealing::LinkAddresses, &sealed, b"here"),
            None
        );
    }

    #[test]
    fn a_secret_key_that_is_none_is_not_repeated() {
        let name = "ZETTEL_SECRET_KEY";
        let good = "0123456789abcdefABCDEF0123456789".repeat(2);
        let shown = format!(
            "{:?}",
            SecretKey::parse(name, &format!(" {good}\n")).unwrap()
        );
        assert_eq!(shown, "SecretKey([redacted])");
        for bad in ["hunter2", &good[1..], &good.replacen('0', "g", 1), ""] {
            let error = format!("{:#}", SecretKey::parse(name, bad).unwrap_err());
            assert_eq!(
                error,
                "ZETTEL_SECRET_KEY must be 64 hexadecimal digits. Make one with `openssl rand -hex 32`"
            );
        }
    }
}
