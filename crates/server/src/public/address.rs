//! The addresses of public links: where a new one is made, and where one that is kept is opened again.
//!
//! An address is `<the server>/shared/<secret>`. The database has the hash of the secret, by which a visitor is
//! found, and the secret itself, for whoever has full access to the page and asks for the address again. With
//! `ZETTEL_SECRET_KEY` it is sealed there, and without it is stored as it is. A server that gets a key later
//! leaves what is there as it is and seals each address that it makes from then on.
//!
//! What is sealed is bound to its link, so it opens in no other row, and whatever is kept counts as the address
//! only if it has the hash that visitors are found by. `zettel verify` asks the same of every link.

use zettel_api::{PublicLinkSecret, SecretUrl};
use zettel_db::SecretHash;
use zettel_db::public::{KeptAddress, LinkPlace, NewAddress, SealedAddress, StoredAddress};

use crate::app_error::AppError;
use crate::auth::random_bytes;
use crate::config::PublicUrl;
use crate::vault::{Sealing, SecretKey, Vault};

/// What the handlers share.
#[derive(Debug)]
pub(crate) struct Addresses {
    /// `None` without `ZETTEL_SECRET_KEY`: addresses are kept as they are.
    vault: Option<Vault>,
}

/// The id of the workspace and of the link. Both have a fixed length.
fn bound_to(place: LinkPlace) -> Vec<u8> {
    [
        place.workspace.0.as_bytes().as_slice(),
        place.link.0.as_bytes(),
    ]
    .concat()
}

/// The address that holds a secret. The secret is in the path, where servers see it: a page that can be read
/// without the UI, or listed by search engines one day, has to have an address of its own.
pub(crate) fn address_of(public_url: &PublicUrl, secret: &PublicLinkSecret) -> SecretUrl {
    let path = format!("/shared/{}", secret.expose());
    SecretUrl::new(public_url.link(&path))
}

impl Addresses {
    pub(crate) fn new(secret_key: Option<&SecretKey>) -> Self {
        Self {
            vault: secret_key.map(Vault::new),
        }
    }

    /// A new secret for the link at `place`, with what is stored of it. **The only place that makes the two**,
    /// so what is kept is always of the secret that visitors are found by.
    pub(crate) fn make(
        &self,
        place: LinkPlace,
    ) -> Result<(PublicLinkSecret, NewAddress), AppError> {
        let secret = PublicLinkSecret::from_bytes(&random_bytes()?);
        let kept = match &self.vault {
            None => KeptAddress::Plain(secret.clone()),
            Some(vault) => KeptAddress::Sealed(seal(vault, &secret, place)?),
        };
        let new = NewAddress::new(place, SecretHash::of(&secret), kept);
        Ok((secret, new))
    }

    /// Whether what is stored of an address opens here, and is the address of its link: what `zettel verify`
    /// asks of each one that is kept.
    pub(crate) fn opens(&self, stored: &StoredAddress) -> bool {
        self.open(stored).is_some()
    }

    /// The secret behind what is stored of an address. `None` if nothing is kept, if it takes
    /// another key than this server has, or if it is not the address of the link. **The only way from what is kept to
    /// an address.**
    pub(crate) fn open(&self, stored: &StoredAddress) -> Option<PublicLinkSecret> {
        let secret = match (&stored.kept, &self.vault) {
            (KeptAddress::ShownOnce, _) | (KeptAddress::Sealed(_), None) => None,
            (KeptAddress::Plain(secret), _) => Some(secret.clone()),
            (KeptAddress::Sealed(sealed), Some(vault)) => open(vault, sealed, stored.place),
        };
        // One of another secret leads nowhere, or to another link.
        secret.filter(|secret| SecretHash::of(secret).matches(stored.hash.as_bytes()))
    }
}

fn seal(
    vault: &Vault,
    secret: &PublicLinkSecret,
    place: LinkPlace,
) -> Result<SealedAddress, AppError> {
    let text = secret.expose().as_bytes();
    let sealed = vault.seal(Sealing::LinkAddresses, text, &bound_to(place));
    let sealed = sealed.map_err(AppError::Internal)?;
    SealedAddress::new(sealed)
        .ok_or_else(|| AppError::Internal(anyhow::anyhow!("a sealed address of another length")))
}

fn open(vault: &Vault, sealed: &SealedAddress, place: LinkPlace) -> Option<PublicLinkSecret> {
    let opened = vault.open(Sealing::LinkAddresses, sealed.as_bytes(), &bound_to(place))?;
    PublicLinkSecret::try_from(String::from_utf8(opened).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use zettel_api::{PageId, PublicLinkId, WorkspaceId};

    use super::*;
    use crate::vault::SEAL_BYTES;

    fn addresses(digits: &str) -> Addresses {
        let key = SecretKey::parse("ZETTEL_SECRET_KEY", &digits.repeat(32)).unwrap();
        Addresses::new(Some(&key))
    }

    fn place() -> LinkPlace {
        LinkPlace {
            workspace: WorkspaceId::generate(),
            link: PublicLinkId::generate(),
        }
    }

    /// What the database would give back for an address that was made.
    fn stored(place: LinkPlace, new: &NewAddress, kept: KeptAddress) -> StoredAddress {
        StoredAddress {
            place,
            page: PageId::generate(),
            hash: *new.hash(),
            kept,
        }
    }

    fn kept(of: &Addresses, place: LinkPlace) -> (PublicLinkSecret, NewAddress, SealedAddress) {
        let (secret, new) = of.make(place).unwrap();
        let KeptAddress::Sealed(sealed) = new.kept().clone() else {
            panic!("nothing is sealed");
        };
        (secret, new, sealed)
    }

    #[test]
    fn a_secret_is_as_long_sealed_as_the_table_says() {
        let secret = PublicLinkSecret::from_bytes(&[7; 32]);
        assert_eq!(secret.expose().len() + SEAL_BYTES, SealedAddress::BYTES);
    }

    #[test]
    fn an_address_opens_for_its_link_with_its_key_and_is_the_one_of_the_hash() {
        let (ours, here) = (addresses("ab"), place());
        let (secret, new, sealed) = kept(&ours, here);
        assert!(
            !sealed
                .as_bytes()
                .windows(8)
                .any(|part| part == &secret.expose().as_bytes()[..8])
        );
        let whole = stored(here, &new, KeptAddress::Sealed(sealed.clone()));
        let Some(opened) = ours.open(&whole) else {
            panic!("it does not open");
        };
        assert_eq!(opened.expose(), secret.expose());
        assert!(ours.opens(&whole));

        // In another row, in another workspace, and with another key.
        for elsewhere in [
            LinkPlace {
                link: PublicLinkId::generate(),
                ..here
            },
            LinkPlace {
                workspace: WorkspaceId::generate(),
                ..here
            },
        ] {
            let moved = stored(elsewhere, &new, KeptAddress::Sealed(sealed.clone()));
            assert!(ours.open(&moved).is_none());
        }
        assert!(addresses("ac").open(&whole).is_none());
        assert!(!addresses("ac").opens(&whole));

        // Sealed for this link, and of a secret that is not the one that visitors are found by.
        let (_, other, _) = kept(&ours, here);
        let swapped = stored(here, &other, KeptAddress::Sealed(sealed.clone()));
        assert!(ours.open(&swapped).is_none());

        for at in 0..SealedAddress::BYTES {
            let mut changed = sealed.as_bytes().to_vec();
            changed[at] ^= 1;
            let changed = KeptAddress::Sealed(SealedAddress::new(changed).unwrap());
            let changed = stored(here, &new, changed);
            assert!(ours.open(&changed).is_none(), "byte {at}");
        }
    }

    #[test]
    fn a_server_without_a_secret_key_keeps_an_address_as_it_is_and_opens_none_that_is_sealed() {
        let (none, ours, here) = (Addresses::new(None), addresses("ab"), place());
        let (secret, new) = none.make(here).unwrap();
        assert_eq!(new.kept(), &KeptAddress::Plain(secret.clone()));
        let plain = stored(here, &new, new.kept().clone());
        // Also on a server that has got a key since.
        for server in [&none, &ours] {
            let Some(opened) = server.open(&plain) else {
                panic!("it does not open");
            };
            assert_eq!(opened, secret);
        }

        let (_, new, sealed) = kept(&ours, here);
        let whole = stored(here, &new, KeptAddress::Sealed(sealed));
        assert!(none.open(&whole).is_none());
        // Not the secret that visitors are found by.
        let swapped = stored(here, &new, KeptAddress::Plain(secret));
        assert!(none.open(&swapped).is_none());
        // From a version that kept none.
        let old = stored(here, &new, KeptAddress::ShownOnce);
        assert!(none.open(&old).is_none());
        assert!(ours.open(&old).is_none());
    }

    #[test]
    fn the_address_has_the_secret_in_its_path() {
        let url = PublicUrl::parse("https://notes.example.org").unwrap();
        let secret = PublicLinkSecret::from_bytes(&[0xab; 32]);
        let address = address_of(&url, &secret);
        let expected = format!("https://notes.example.org/shared/{}", "ab".repeat(32));
        assert_eq!(address.expose(), expected);
        assert_eq!(format!("{address:?}"), "SecretUrl(..)");
    }
}
