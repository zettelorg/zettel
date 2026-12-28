//! Keys of providers at rest: sealed with a key that is not in the database.
//!
//! Whoever has a copy of the database alone, such as a backup, has no key of anybody. A sealed key is bound to its
//! connection, its provider and its origin, so moving it to another row, or changing the address in the database,
//! leaves something that does not open.

use std::fmt;

use anyhow::{Context as _, anyhow};
use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::hkdf::{HKDF_SHA256, Prk, Salt};
use zettel_ai::ProviderKey;
use zettel_api::{AiConnectionId, AiKey, AiProvider};
use zettel_db::assistant::{KeyOfConnection, SealedKey, StoredConnection};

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

/// What a sealed key is for. It opens for nothing else.
#[derive(Debug, Clone, Copy)]
pub(super) struct Purpose<'a> {
    pub(super) connection: AiConnectionId,
    pub(super) provider: AiProvider,
    pub(super) origin: &'a str,
}

impl<'a> From<&'a StoredConnection> for Purpose<'a> {
    fn from(stored: &'a StoredConnection) -> Self {
        Self {
            connection: stored.id,
            provider: stored.provider,
            origin: stored.origin.as_str(),
        }
    }
}

impl<'a> From<&'a KeyOfConnection> for Purpose<'a> {
    fn from(stored: &'a KeyOfConnection) -> Self {
        Self {
            connection: stored.connection,
            provider: stored.provider,
            origin: stored.origin.as_str(),
        }
    }
}

impl Purpose<'_> {
    /// The id has a fixed length and no provider has a line break in it, so no two are alike.
    fn bytes(&self) -> Vec<u8> {
        let mut bytes = self.connection.0.as_bytes().to_vec();
        bytes.extend(self.provider.as_str().bytes());
        bytes.push(b'\n');
        bytes.extend(self.origin.bytes());
        bytes
    }
}

pub(super) struct Vault(Prk);

impl fmt::Debug for Vault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Vault(..)")
    }
}

/// The secret key itself seals nothing, so that it can serve for something else as well.
const LABEL: &[&[u8]] = &[b"keys of the assistant's connections"];

impl Vault {
    pub(super) fn new(SecretKey(secret): &SecretKey) -> Self {
        Self(Salt::new(HKDF_SHA256, b"zettel").extract(secret.expose()))
    }

    fn key(&self) -> Option<LessSafeKey> {
        let key = self.0.expand(LABEL, &CHACHA20_POLY1305).ok()?;
        Some(LessSafeKey::new(UnboundKey::from(key)))
    }

    /// `nonce || ciphertext || tag`. The only place where a key that somebody typed is read.
    pub(super) fn seal(&self, key: &AiKey, purpose: Purpose<'_>) -> anyhow::Result<SealedKey> {
        let random = random_bytes().context("no random bytes")?;
        let nonce: [u8; NONCE_LEN] = std::array::from_fn(|at| random[at]);
        let mut text = key.expose().as_bytes().to_vec();
        let aad = Aad::from(purpose.bytes());
        // So few are ever sealed that a random nonce does not come twice.
        let once = Nonce::assume_unique_for_key(nonce);
        let sealed = self
            .key()
            .and_then(|key| key.seal_in_place_append_tag(once, aad, &mut text).ok());
        sealed.context("a key could not be sealed")?;
        Ok(SealedKey::new([&nonce[..], &text].concat()))
    }

    /// `None` if it was sealed with another secret key, or for something else. The only way from what is stored to
    /// a key that a provider takes.
    pub(super) fn open(&self, sealed: &SealedKey, purpose: Purpose<'_>) -> Option<ProviderKey> {
        let (nonce, text) = sealed.as_bytes().split_at_checked(NONCE_LEN)?;
        let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
        let mut text = text.to_vec();
        let aad = Aad::from(purpose.bytes());
        let key = self.key()?;
        let opened = key.open_in_place(nonce, aad, &mut text).ok()?;
        let opened = String::from_utf8(opened.to_vec()).ok()?;
        Some(ProviderKey::new(opened))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGIN: &str = "https://api.example.org";

    fn vault(digits: &str) -> Vault {
        Vault::new(&SecretKey::parse("ZETTEL_SECRET_KEY", &digits.repeat(32)).unwrap())
    }

    #[test]
    fn a_key_opens_for_what_it_was_sealed_for_and_nothing_else() {
        let ours = vault("ab");
        let key = AiKey::try_from("sk-made-up-0123456789".to_owned()).unwrap();
        let purpose = Purpose {
            connection: AiConnectionId::generate(),
            provider: AiProvider::Claude,
            origin: ORIGIN,
        };
        let sealed = ours.seal(&key, purpose).unwrap();
        let bytes = sealed.as_bytes();
        assert!(!bytes.windows(4).any(|part| part == b"made"));
        assert_eq!(format!("{sealed:?}"), "SealedKey(..)");
        let opened = ours.open(&sealed, purpose).unwrap();
        assert_eq!(opened, ProviderKey::new(key.expose().to_owned()));
        assert_ne!(sealed, ours.seal(&key, purpose).unwrap());

        for other in [
            Purpose {
                connection: AiConnectionId::generate(),
                ..purpose
            },
            Purpose {
                provider: AiProvider::Compatible,
                ..purpose
            },
            Purpose {
                origin: "https://api.example.org.example.net",
                ..purpose
            },
        ] {
            assert_eq!(ours.open(&sealed, other), None, "{other:?}");
        }
        assert_eq!(vault("ac").open(&sealed, purpose), None);
        for at in 0..bytes.len() {
            let mut changed = bytes.to_vec();
            changed[at] ^= 1;
            let changed = SealedKey::new(changed);
            assert_eq!(ours.open(&changed, purpose), None, "byte {at}");
            let short = SealedKey::new(bytes[..at].to_vec());
            assert_eq!(ours.open(&short, purpose), None, "{at} bytes");
        }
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
