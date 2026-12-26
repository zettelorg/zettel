//! How much memory is taken because of whom.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use zettel_api::{UserId, WorkspaceId};

/// Whom an amount counts for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Owner {
    All,
    Workspace(WorkspaceId),
    Account(UserId),
}

/// How much there is, in bytes. A workspace, and a single account, can take only a part of it, so that
/// others always find room.
#[derive(Debug, Clone, Copy)]
pub(super) struct Caps {
    pub(super) in_all: usize,
    pub(super) workspace: usize,
    pub(super) account: usize,
}

impl Caps {
    fn of(self, owner: Owner) -> usize {
        match owner {
            Owner::All => self.in_all,
            Owner::Workspace(_) => self.workspace,
            Owner::Account(_) => self.account,
        }
    }
}

/// Adds up what is taken. Clones share it, and whoever has nothing is forgotten.
#[derive(Debug, Clone)]
pub(super) struct Ledger {
    caps: Caps,
    taken: Arc<Mutex<HashMap<Owner, usize>>>,
}

impl Ledger {
    pub(super) fn new(caps: Caps) -> Self {
        Self {
            caps,
            taken: Arc::default(),
        }
    }

    /// Takes `bytes` for all of these owners, or nothing if that is more than one of them may have. Whoever has
    /// nothing yet gets anything: a page that is larger than somebody's part could never be opened otherwise.
    pub(super) fn take(&self, owners: Vec<Owner>, bytes: usize) -> Option<Load> {
        let taken = self.lock();
        let is_over = |owner: &Owner| {
            let before = taken.get(owner).copied().unwrap_or_default();
            before > 0 && before.saturating_add(bytes) > self.caps.of(*owner)
        };
        if owners.iter().any(is_over) {
            return None;
        }
        drop(taken);
        let mut load = self.weigh(owners);
        load.set(bytes);
        Some(load)
    }

    /// For something that is weighed from time to time, and is there whether it fits or not.
    pub(super) fn weigh(&self, owners: Vec<Owner>) -> Load {
        Load {
            ledger: self.clone(),
            owners,
            bytes: 0,
        }
    }

    pub(super) fn taken(&self, owner: Owner) -> usize {
        self.lock().get(&owner).copied().unwrap_or_default()
    }

    /// Nothing that holds the lock can leave the map half changed, so a panic does not spoil it.
    fn lock(&self) -> MutexGuard<'_, HashMap<Owner, usize>> {
        self.taken.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// An amount that counts until it is dropped.
#[derive(Debug)]
pub(super) struct Load {
    ledger: Ledger,
    owners: Vec<Owner>,
    bytes: usize,
}

impl Load {
    /// Counts this much from now on, whatever the caps say. Who comes next is refused.
    pub(super) fn set(&mut self, bytes: usize) {
        if bytes == self.bytes {
            return;
        }
        let mut taken = self.ledger.lock();
        for owner in &self.owners {
            let amount = taken.entry(*owner).or_default();
            *amount = amount.saturating_sub(self.bytes).saturating_add(bytes);
            if *amount == 0 {
                taken.remove(owner);
            }
        }
        drop(taken);
        self.bytes = bytes;
    }
}

impl Drop for Load {
    fn drop(&mut self) {
        self.set(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAPS: Caps = Caps {
        in_all: 100,
        workspace: 70,
        account: 50,
    };

    fn owners(workspace: WorkspaceId, account: UserId) -> Vec<Owner> {
        vec![
            Owner::All,
            Owner::Workspace(workspace),
            Owner::Account(account),
        ]
    }

    #[test]
    fn neither_an_account_nor_a_workspace_takes_what_is_there_for_others() {
        let ledger = Ledger::new(CAPS);
        let (home, office) = (WorkspaceId::generate(), WorkspaceId::generate());
        let (ana, ben, cleo) = (UserId::generate(), UserId::generate(), UserId::generate());
        let first = ledger.take(owners(home, ana), 50).unwrap();
        assert!(ledger.take(owners(home, ana), 1).is_none());
        // Ben has room of his own, but his workspace does not.
        let _second = ledger.take(owners(home, ben), 20).unwrap();
        assert!(ledger.take(owners(home, ben), 1).is_none());
        let _third = ledger.take(owners(office, ben), 30).unwrap();
        assert!(ledger.take(owners(office, cleo), 1).is_none(), "all of it");
        drop(first);
        ledger.take(owners(home, cleo), 50).unwrap();
        // A refusal counted for nobody.
        assert_eq!(ledger.taken(Owner::All), 50);

        let huge = ledger.take(vec![Owner::Account(ana)], 1_000).unwrap();
        assert!(ledger.take(vec![Owner::Account(ana)], 1).is_none());
        drop(huge);
    }

    #[test]
    fn what_is_weighed_counts_even_if_it_is_too_much() {
        let ledger = Ledger::new(CAPS);
        let (home, ana) = (WorkspaceId::generate(), UserId::generate());
        let mut load = ledger.weigh(owners(home, ana));
        load.set(120);
        assert_eq!(ledger.taken(Owner::Account(ana)), 120);
        assert!(ledger.take(vec![Owner::All], 0).is_none());
        load.set(10);
        assert_eq!(ledger.taken(Owner::All), 10);
        drop(load);
        assert!(ledger.lock().is_empty(), "nobody is remembered for nothing");
    }
}
