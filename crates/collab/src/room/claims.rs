//! Whose each client id is.
//!
//! Yjs believes whoever writes under an id. If somebody else wrote Ana's next words, her own would
//! count as known and be thrown away behind a "Saved". So an id belongs to one account, and one
//! socket at a time writes under it.

use std::collections::BTreeMap;

use zettel_api::UserId;
use zettel_doc::engine::ClientId;

use crate::batch::{ClientRow, PeerId};

#[derive(Debug)]
struct Claim {
    account: UserId,
    holder: Option<PeerId>,
    /// An update under it was taken, now or earlier: the id is the account's for good.
    is_used: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Claims(BTreeMap<ClientId, Claim>);

/// The id belongs to somebody else.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Taken;

impl Claims {
    /// Whether this room knows whose the id is.
    pub(crate) fn knows(&self, client: ClientId) -> bool {
        self.0.contains_key(&client)
    }

    /// The memory that this takes.
    pub(crate) fn held(&self) -> usize {
        self.0.len() * 2 * size_of::<(ClientId, Claim)>()
    }

    /// Gives the id to a socket. `owner` is whose it is in the database. Returns the socket that had
    /// it until now, which has to go.
    pub(crate) fn reserve(
        &mut self,
        client: ClientId,
        account: UserId,
        owner: Option<UserId>,
        peer: PeerId,
    ) -> Result<Option<PeerId>, Taken> {
        let known = self.0.get(&client).map(|claim| claim.account);
        if known.or(owner).is_some_and(|owner| owner != account) {
            return Err(Taken);
        }
        let claim = self.0.entry(client).or_insert(Claim {
            account,
            holder: None,
            is_used: owner.is_some(),
        });
        Ok(claim.holder.replace(peer))
    }

    /// Whether the first update under this id is still to come.
    pub(crate) fn is_unused(&self, client: ClientId) -> bool {
        self.0.get(&client).is_some_and(|claim| !claim.is_used)
    }

    /// Notes that an update was taken. The first time, returns what has to be stored with it.
    pub(crate) fn write(&mut self, client: ClientId) -> Option<ClientRow> {
        let claim = self.0.get_mut(&client).filter(|claim| !claim.is_used)?;
        claim.is_used = true;
        let account = claim.account;
        Some(ClientRow { client, account })
    }

    /// The first update under it was not stored after all, and none came after it.
    pub(crate) fn unwrite(&mut self, client: ClientId) {
        if let Some(claim) = self.0.get_mut(&client) {
            claim.is_used = false;
        }
    }

    /// The socket has gone. An id that was never used is free again, or whoever opens pages without
    /// typing would use them up.
    pub(crate) fn release(&mut self, client: ClientId, peer: PeerId) {
        let Some(claim) = self.0.get_mut(&client) else {
            return;
        };
        if claim.holder == Some(peer) {
            claim.holder = None;
            if !claim.is_used {
                self.0.remove(&client);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLD: PeerId = PeerId(1);
    const NEW: PeerId = PeerId(2);

    fn account(number: u128) -> UserId {
        UserId(uuid::Uuid::from_u128(number))
    }

    fn id() -> ClientId {
        ClientId::new(7).unwrap()
    }

    #[test]
    fn the_same_account_replaces_its_older_socket() {
        let mut claims = Claims::default();
        assert_eq!(claims.reserve(id(), account(1), None, OLD), Ok(None));
        assert_eq!(claims.reserve(id(), account(1), None, NEW), Ok(Some(OLD)));
        // The older one leaves after that, and takes nothing with it.
        claims.release(id(), OLD);
        assert_eq!(claims.reserve(id(), account(2), None, OLD), Err(Taken));
    }

    #[test]
    fn an_id_that_was_never_used_is_free_again() {
        let mut claims = Claims::default();
        assert_eq!(claims.reserve(id(), account(1), None, OLD), Ok(None));
        claims.release(id(), OLD);
        assert_eq!(claims.reserve(id(), account(2), None, NEW), Ok(None));
    }

    #[test]
    fn an_id_that_was_used_belongs_to_the_account_for_good() {
        let mut claims = Claims::default();
        assert_eq!(claims.reserve(id(), account(1), None, OLD), Ok(None));
        assert!(claims.write(id()).is_some());
        assert_eq!(claims.write(id()), None);
        claims.release(id(), OLD);
        assert_eq!(claims.reserve(id(), account(2), None, NEW), Err(Taken));
        assert_eq!(claims.reserve(id(), account(1), None, NEW), Ok(None));
    }

    #[test]
    fn the_owner_in_the_database_counts() {
        let mut claims = Claims::default();
        let owner = Some(account(1));
        assert_eq!(claims.reserve(id(), account(2), owner, OLD), Err(Taken));
        assert!(!claims.knows(id()));
        assert_eq!(claims.reserve(id(), account(1), owner, OLD), Ok(None));
        assert_eq!(claims.write(id()), None, "its row is there");
    }
}
