//! What the server has to be able to read again, at rest: sealed with a key that is not in the database.
//!
//! Whoever has a copy of the database alone, such as a backup, can open nothing of it. Each kind of thing is
//! sealed with a key of its own, made from `ZETTEL_SECRET_KEY`, and bound to what it belongs to, so that nothing
//! opens as another kind, or in another row.

use std::fmt;

use anyhow::{Context as _, anyhow};
use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::hkdf::{HKDF_SHA256, Prk, Salt};

use crate::Redacted;
use crate::auth::random_bytes;

/// `ZETTEL_SECRET_KEY`, which seals what the server has to be able to read again.
#[derive(Debug, Clone)]
pub struct SecretKey(Redacted<[u8; 32]>);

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

pub(crate) struct Vault(Prk);

impl fmt::Debug for Vault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Vault(..)")
    }
}

/// What sealing adds to a text: the nonce before it and the tag behind it.
#[cfg(test)]
pub(crate) const SEAL_BYTES: usize = NONCE_LEN + 16;

impl Vault {
    pub(crate) fn new(SecretKey(secret): &SecretKey) -> Self {
        Self(Salt::new(HKDF_SHA256, b"zettel").extract(secret.expose()))
    }

    fn key(&self, sealing: Sealing) -> Option<LessSafeKey> {
        let label = [sealing.label()];
        let key = self.0.expand(&label, &CHACHA20_POLY1305).ok()?;
        Some(LessSafeKey::new(UnboundKey::from(key)))
    }

    /// `nonce || ciphertext || tag`. It opens only with what it is `bound_to`.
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
        let sealed = self.key(sealing).and_then(|key| {
            key.seal_in_place_append_tag(once, Aad::from(bound_to), &mut text)
                .ok()
        });
        sealed.context("it could not be sealed")?;
        Ok([&nonce[..], &text].concat())
    }

    /// `None` if it was sealed with another secret key, as another kind, or bound to something else.
    pub(crate) fn open(&self, sealing: Sealing, sealed: &[u8], bound_to: &[u8]) -> Option<Vec<u8>> {
        let (nonce, text) = sealed.split_at_checked(NONCE_LEN)?;
        let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
        let mut text = text.to_vec();
        let key = self.key(sealing)?;
        let opened = key
            .open_in_place(nonce, Aad::from(bound_to), &mut text)
            .ok()?;
        Some(opened.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault(digits: &str) -> Vault {
        Vault::new(&SecretKey::parse("ZETTEL_SECRET_KEY", &digits.repeat(32)).unwrap())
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
