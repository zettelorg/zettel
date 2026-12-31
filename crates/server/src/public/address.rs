//! The addresses of public links: where a new one is made, and where one that is kept is opened again.
//!
//! An address is `<the server>/shared/<secret>`. The database has the hash of the secret, by which a visitor is
//! found, and the secret itself, for whoever has full access to the page and asks for the address again. With
//! `ZETTEL_SECRET_KEY` it is sealed there, and without it is stored as it is. A server that gets a key later
//! leaves what is there as it is and seals each address that it makes from then on.
//!
//! What is sealed is bound to its link, so it opens in no other row, and whatever is kept counts as the address
//! only if it has the hash that visitors are found by. `zettel verify` asks the same of every link.

use anyhow::Context as _;
use zettel_api::{PublicLinkSecret, SecretUrl};
use zettel_db::SecretHash;
use zettel_db::public::{
    ClosedAddress, KeptAddress, LinkPlace, NewAddress, SealedAddress, StoredAddress,
};

use crate::app_error::AppError;
use crate::auth::random_bytes;
use crate::config::PublicUrl;
use crate::vault::{Resealed, Sealing, SecretKeys, Tried, Vault};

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
    pub(crate) fn new(secret_key: Option<&SecretKeys>) -> Self {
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

    /// Why what is stored of an address does not open here: what `zettel verify` asks of each one that is kept.
    /// `None` if it opens, and is the address of its link.
    pub(crate) fn why_closed(&self, stored: &StoredAddress) -> Option<ClosedAddress> {
        self.open(stored).err()
    }

    /// The secret behind what is stored of an address. **The only way from what is kept to an address.**
    pub(crate) fn open(&self, stored: &StoredAddress) -> Result<PublicLinkSecret, ClosedAddress> {
        let (secret, otherwise) = match (&stored.kept, &self.vault) {
            (KeptAddress::ShownOnce, _) => return Err(ClosedAddress::NotKept),
            (KeptAddress::Sealed(_), None) => return Err(ClosedAddress::NoKey),
            (KeptAddress::Plain(secret), _) => (secret.clone(), ClosedAddress::DamagedPlain),
            (KeptAddress::Sealed(sealed), Some(vault)) => {
                let opened = open(vault, sealed, stored.place);
                let opened = opened.ok_or(ClosedAddress::AnotherKey)?;
                (opened, ClosedAddress::DamagedSealed)
            }
        };
        // One of another secret leads nowhere, or to another link.
        if SecretHash::of(&secret).matches(stored.hash.as_bytes()) {
            Ok(secret)
        } else {
            Err(otherwise)
        }
    }
}

/// What the log of the server says of an address that somebody has asked for and that does not open. `None` for
/// a link that has none, which is nothing wrong.
pub(crate) fn closed_words(why: ClosedAddress) -> Option<&'static str> {
    match why {
        ClosedAddress::NotKept => None,
        ClosedAddress::NoKey => Some("it is sealed, and ZETTEL_SECRET_KEY is not set"),
        ClosedAddress::AnotherKey => Some(
            "it was sealed with another ZETTEL_SECRET_KEY than the one that is set, or it is damaged",
        ),
        ClosedAddress::DamagedSealed => Some(
            "what is stored of it is damaged, though ZETTEL_SECRET_KEY is the right one: the link needs a new address",
        ),
        ClosedAddress::DamagedPlain => Some(
            "what is stored of it is damaged, and it was not sealed: the link needs a new address",
        ),
    }
}

/// With which key what is kept of an address opens. `None` for one that is not sealed.
pub(crate) fn tried(vault: &Vault, stored: &StoredAddress) -> Option<Tried> {
    let KeptAddress::Sealed(sealed) = &stored.kept else {
        return None;
    };
    let bound_to = bound_to(stored.place);
    Some(vault.try_open(Sealing::LinkAddresses, sealed.as_bytes(), &bound_to))
}

/// The same address sealed with the present key, if it is sealed with one from before. One that is stored as it is stays so.
pub(crate) fn seal_again(
    vault: &Vault,
    stored: &StoredAddress,
) -> anyhow::Result<Option<SealedAddress>> {
    let KeptAddress::Sealed(sealed) = &stored.kept else {
        return Ok(None);
    };
    let bound_to = bound_to(stored.place);
    let again = vault.seal_again(Sealing::LinkAddresses, sealed.as_bytes(), &bound_to)?;
    let again = again.map(Resealed::into_bytes).map(SealedAddress::new);
    again
        .map(|again| again.context("a sealed address of another length"))
        .transpose()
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
    use crate::vault::{SEAL_BYTES, SecretKey};

    fn addresses(digits: &str) -> Addresses {
        let key = SecretKey::parse("ZETTEL_SECRET_KEY", &digits.repeat(32)).unwrap();
        Addresses::new(Some(&key.into()))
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
        let Ok(opened) = ours.open(&whole) else {
            panic!("it does not open");
        };
        assert_eq!(opened.expose(), secret.expose());
        assert_eq!(ours.why_closed(&whole), None);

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
            assert_eq!(ours.why_closed(&moved), Some(ClosedAddress::AnotherKey));
        }
        assert_eq!(
            addresses("ac").why_closed(&whole),
            Some(ClosedAddress::AnotherKey)
        );

        // Sealed for this link, and of a secret that is not the one that visitors are found by.
        let (_, other, _) = kept(&ours, here);
        let swapped = stored(here, &other, KeptAddress::Sealed(sealed.clone()));
        assert_eq!(
            ours.why_closed(&swapped),
            Some(ClosedAddress::DamagedSealed)
        );

        for at in 0..SealedAddress::BYTES {
            let mut changed = sealed.as_bytes().to_vec();
            changed[at] ^= 1;
            let changed = KeptAddress::Sealed(SealedAddress::new(changed).unwrap());
            let changed = stored(here, &new, changed);
            let why = ours.why_closed(&changed);
            assert_eq!(why, Some(ClosedAddress::AnotherKey), "byte {at}");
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
            let Ok(opened) = server.open(&plain) else {
                panic!("it does not open");
            };
            assert_eq!(opened, secret);
        }

        let (_, new, sealed) = kept(&ours, here);
        let whole = stored(here, &new, KeptAddress::Sealed(sealed));
        assert_eq!(none.why_closed(&whole), Some(ClosedAddress::NoKey));
        // Not the secret that visitors are found by.
        let swapped = stored(here, &new, KeptAddress::Plain(secret));
        assert_eq!(none.why_closed(&swapped), Some(ClosedAddress::DamagedPlain));
        // From a version that kept none.
        let old = stored(here, &new, KeptAddress::ShownOnce);
        assert_eq!(none.why_closed(&old), Some(ClosedAddress::NotKept));
        assert_eq!(ours.why_closed(&old), Some(ClosedAddress::NotKept));
    }

    /// Whoever reads the log looks for another key only where one can help.
    #[test]
    fn each_reason_has_its_own_words_in_the_log() {
        let said = |why| closed_words(why).unwrap();
        assert_eq!(closed_words(ClosedAddress::NotKept), None);
        assert!(said(ClosedAddress::NoKey).contains("ZETTEL_SECRET_KEY is not set"));
        assert!(said(ClosedAddress::AnotherKey).contains("another ZETTEL_SECRET_KEY"));
        assert!(said(ClosedAddress::DamagedSealed).contains("ZETTEL_SECRET_KEY is the right one"));
        assert!(!said(ClosedAddress::DamagedPlain).contains("ZETTEL_SECRET_KEY"));
        for damaged in [ClosedAddress::DamagedSealed, ClosedAddress::DamagedPlain] {
            assert!(said(damaged).ends_with("the link needs a new address"));
        }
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
