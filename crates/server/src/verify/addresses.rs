//! The addresses of public links that are kept to be shown again: whether each is the address by which its link is
//! found, and whether the secret key of the server still opens those that are sealed.
//!
//! A link works without that: a visitor is found by a hash. An address that does not open can only not be copied
//! any more, and a new one takes its place.

use zettel_db::DbError;

use super::{Look, News, PART, Sealed, readable};
use crate::public::Addresses;
use crate::vault::SecretKey;

impl<F: FnMut(News)> Look<'_, F> {
    pub(super) async fn at_addresses(
        &mut self,
        secret_key: Option<&SecretKey>,
    ) -> Result<(), DbError> {
        let addresses = Addresses::new(secret_key);
        let (mut sealed, mut damaged_sealed) = (0, 0);
        let mut walk = self.walk;
        // A table that cannot be read is named already, and this ends at what cannot be read of it.
        while let Some(part) =
            readable(self.db.inspect_link_addresses(&mut walk, PART).await)?.flatten()
        {
            for address in &part.kept {
                let is_sealed = address.is_sealed();
                // Without the key nobody can say whether one that is sealed opens.
                let is_damaged = (secret_key.is_some() || !is_sealed) && !addresses.opens(address);
                let (all, damaged) = if is_sealed {
                    (&mut sealed, &mut damaged_sealed)
                } else {
                    let found = &mut self.found;
                    (
                        &mut found.plain_addresses,
                        &mut found.damaged_plain_addresses,
                    )
                };
                *all += 1;
                if is_damaged {
                    *damaged += 1;
                    let (link, page) = (address.place.link, address.page);
                    (self.tell)(News::DamagedAddress { link, page });
                }
            }
        }
        self.found.sealed_addresses = Sealed::found(sealed, secret_key.map(|_| damaged_sealed));
        Ok(())
    }
}
