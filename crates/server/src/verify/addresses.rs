//! The addresses of public links that are kept to be shown again: whether the secret key of the server still
//! opens each of them, and whether it is the address by which its link is found.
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
        let addresses = secret_key.map(|secret_key| Addresses::new(Some(secret_key)));
        let (mut stored, mut damaged) = (0, 0);
        let mut walk = self.walk;
        // A table that cannot be read is named already, and this ends at what cannot be read of it.
        while let Some(part) =
            readable(self.db.inspect_link_addresses(&mut walk, PART).await)?.flatten()
        {
            stored += part.sealed.len() as u64;
            let Some(addresses) = &addresses else {
                continue;
            };
            for address in part.sealed.iter().filter(|it| !addresses.opens(it)) {
                damaged += 1;
                let (link, page) = (address.place.link, address.page);
                (self.tell)(News::DamagedAddress { link, page });
            }
        }
        self.found.addresses = Sealed::found(stored, addresses.map(|_| damaged));
        Ok(())
    }
}
