//! The addresses of public links that are kept to be shown again: whether each is the address by which its link is
//! found, and whether the secret key of the server still opens those that are sealed.
//!
//! A link works without that: a visitor is found by a hash. An address that does not open can only not be copied
//! any more, and a new one takes its place.

use zettel_db::DbError;
use zettel_db::public::ClosedAddress;

use super::{Look, News, PART, Sealed, readable};
use crate::public::Addresses;
use crate::vault::SecretKeys;

impl<F: FnMut(News)> Look<'_, F> {
    pub(super) async fn at_addresses(
        &mut self,
        secret_key: Option<&SecretKeys>,
    ) -> Result<(), DbError> {
        let addresses = Addresses::new(secret_key);
        let (mut sealed, mut another_key, mut damaged_sealed) = (0, 0, 0);
        let (mut plain, mut damaged_plain) = (0, 0);
        let mut walk = self.walk;
        // A table that cannot be read is named already, and this ends at what cannot be read of it.
        while let Some(part) =
            readable(self.db.inspect_link_addresses(&mut walk, PART).await)?.flatten()
        {
            for address in &part.kept {
                *(if address.is_sealed() {
                    &mut sealed
                } else {
                    &mut plain
                }) += 1;
                let Some(why) = addresses.why_closed(address) else {
                    continue;
                };
                *match why {
                    // Without the key nobody can say whether one that is sealed opens.
                    ClosedAddress::NotKept | ClosedAddress::NoKey => continue,
                    ClosedAddress::AnotherKey => &mut another_key,
                    ClosedAddress::DamagedSealed => &mut damaged_sealed,
                    ClosedAddress::DamagedPlain => &mut damaged_plain,
                } += 1;
                let (link, page) = (address.place.link, address.page);
                (self.tell)(News::DamagedAddress { link, page, why });
            }
        }
        let found = &mut self.found;
        found.sealed_addresses =
            Sealed::found(sealed, secret_key.map(|_| another_key + damaged_sealed));
        found.damaged_sealed_addresses = damaged_sealed;
        (found.plain_addresses, found.damaged_plain_addresses) = (plain, damaged_plain);
        Ok(())
    }
}
