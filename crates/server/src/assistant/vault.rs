//! Keys of providers at rest: sealed with a key that is not in the database.
//!
//! Whoever has a copy of the database alone, such as a backup, has no key of anybody. A sealed key is bound to its
//! connection, its provider and its origin, so moving it to another row, or changing the address in the database,
//! leaves something that does not open.

use zettel_ai::ProviderKey;
use zettel_api::{AiConnectionId, AiKey, AiProvider};
use zettel_db::assistant::{KeyOfConnection, SealedKey, StoredConnection};

use crate::vault::{Resealed, Sealing, Tried, Vault};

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

/// The only place where a key that somebody typed is read.
pub(super) fn seal(vault: &Vault, key: &AiKey, purpose: Purpose<'_>) -> anyhow::Result<SealedKey> {
    let text = key.expose().as_bytes();
    let sealed = vault.seal(Sealing::ProviderKeys, text, &purpose.bytes())?;
    Ok(SealedKey::new(sealed))
}

/// `None` if it was sealed with another secret key, or for something else. The only way from what is stored to
/// a key that a provider takes.
pub(super) fn open(vault: &Vault, sealed: &SealedKey, purpose: Purpose<'_>) -> Option<ProviderKey> {
    let opened = vault.open(Sealing::ProviderKeys, sealed.as_bytes(), &purpose.bytes())?;
    Some(ProviderKey::new(String::from_utf8(opened).ok()?))
}

/// With which key it opens.
pub(crate) fn tried(vault: &Vault, stored: &KeyOfConnection) -> Tried {
    let bound_to = Purpose::from(stored).bytes();
    vault.try_open(Sealing::ProviderKeys, stored.key.as_bytes(), &bound_to)
}

/// The same key sealed with the present secret key, if it is sealed with one from before.
pub(crate) fn seal_again(
    vault: &Vault,
    stored: &KeyOfConnection,
) -> anyhow::Result<Option<SealedKey>> {
    let bound_to = Purpose::from(stored).bytes();
    let again = vault.seal_again(Sealing::ProviderKeys, stored.key.as_bytes(), &bound_to)?;
    Ok(again.map(Resealed::into_bytes).map(SealedKey::new))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGIN: &str = "https://api.example.org";

    fn vault(digits: &str) -> Vault {
        let key = crate::SecretKey::parse("ZETTEL_SECRET_KEY", &digits.repeat(32)).unwrap();
        Vault::new(&key.into())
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
        let sealed = seal(&ours, &key, purpose).unwrap();
        let bytes = sealed.as_bytes();
        assert!(!bytes.windows(4).any(|part| part == b"made"));
        assert_eq!(format!("{sealed:?}"), "SealedKey(..)");
        let opened = open(&ours, &sealed, purpose).unwrap();
        assert_eq!(opened, ProviderKey::new(key.expose().to_owned()));
        assert_ne!(sealed, seal(&ours, &key, purpose).unwrap());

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
            assert_eq!(open(&ours, &sealed, other), None, "{other:?}");
        }
        assert_eq!(open(&vault("ac"), &sealed, purpose), None);
        for at in 0..bytes.len() {
            let mut changed = bytes.to_vec();
            changed[at] ^= 1;
            let changed = SealedKey::new(changed);
            assert_eq!(open(&ours, &changed, purpose), None, "byte {at}");
            let short = SealedKey::new(bytes[..at].to_vec());
            assert_eq!(open(&ours, &short, purpose), None, "{at} bytes");
        }
    }
}
