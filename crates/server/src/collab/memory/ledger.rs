//! Sharing something that there is only so much of: memory, or places for sockets.
//!
//! There is one rule: **nobody may have more than what is left for everybody else.** Somebody alone gets a large
//! part. The more there are who want much, the less each of them gets, and whoever comes next still finds as
//! much as any of them has. A fixed share for each account would be too little for one and too much for a hundred.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::Notify;
use tokio::sync::futures::OwnedNotified;
use zettel_api::{UserId, WorkspaceId};

/// Whom an amount counts for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(in crate::collab) enum Owner {
    Account(UserId),
    /// What an account has written into pages, which is part of what it has.
    Writer(UserId),
    Workspace(WorkspaceId),
    All,
}

/// Who takes something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::collab) struct Payer {
    pub(in crate::collab) workspace: WorkspaceId,
    /// `None` is the server itself.
    pub(in crate::collab) account: Option<UserId>,
}

/// What for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::collab) enum Purpose {
    /// To have it.
    Have,
    /// For more text on a page that is open. The last eighth is only for this, and shared by what each account has
    /// written. So whoever has large pages open can still type, however full the server is.
    Write,
}

impl Purpose {
    /// Whose amount may not be more than what is left.
    fn counts(self, account: UserId) -> Owner {
        match self {
            Self::Have => Owner::Account(account),
            Self::Write => Owner::Writer(account),
        }
    }
}

impl Payer {
    pub(in crate::collab) fn owners(self, purpose: Purpose) -> Vec<Owner> {
        let mut owners = vec![Owner::All, Owner::Workspace(self.workspace)];
        if let Some(account) = self.account {
            owners.push(Owner::Account(account));
            if purpose == Purpose::Write {
                owners.push(Owner::Writer(account));
            }
        }
        owners
    }
}

/// There is not enough left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::collab) enum Shortage {
    /// It would be enough if this account had nothing else.
    OfAccount,
    /// Others have it.
    OfAll,
}

/// Amounts of three who have something in common: an account, its workspace, and everybody.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::collab) struct Amounts {
    pub(in crate::collab) account: usize,
    pub(in crate::collab) workspace: usize,
    pub(in crate::collab) all: usize,
}

impl Amounts {
    pub(super) fn add(&mut self, other: Self) {
        self.account += other.account;
        self.workspace += other.workspace;
        self.all += other.all;
    }
}

type Taken = HashMap<Owner, usize>;

/// Adds up what is taken. Clones share it, and whoever has nothing is forgotten.
#[derive(Debug, Clone)]
pub(in crate::collab) struct Ledger {
    size: usize,
    for_writers: usize,
    taken: Arc<Mutex<Taken>>,
    freed: Arc<Notify>,
}

impl Ledger {
    pub(in crate::collab) fn new(size: usize) -> Self {
        Self {
            size,
            for_writers: 0,
            taken: Arc::default(),
            freed: Arc::default(),
        }
    }

    /// One that keeps a part for [`Purpose::Write`].
    pub(in crate::collab) fn with_reserve(size: usize) -> Self {
        Self {
            for_writers: size / 8,
            ..Self::new(size)
        }
    }

    /// Takes so much, or nothing at all.
    pub(in crate::collab) fn take(
        &self,
        payer: Payer,
        purpose: Purpose,
        amount: usize,
    ) -> Result<Load, Shortage> {
        // One lock for asking and taking: many ask at the same moment.
        let mut taken = self.lock();
        self.check(&taken, payer, purpose, amount, Amounts::default())?;
        let owners = payer.owners(purpose);
        change(&mut taken, &owners, 0, amount);
        drop(taken);
        Ok(Load {
            ledger: self.clone(),
            owners,
            amount,
        })
    }

    /// Whether that much can be taken once these amounts are given back.
    pub(in crate::collab) fn would_fit(
        &self,
        payer: Payer,
        purpose: Purpose,
        amount: usize,
        going: Amounts,
    ) -> Result<(), Shortage> {
        self.check(&self.lock(), payer, purpose, amount, going)
    }

    fn check(
        &self,
        taken: &Taken,
        payer: Payer,
        purpose: Purpose,
        amount: usize,
        going: Amounts,
    ) -> Result<(), Shortage> {
        let of = |owner| taken.get(&owner).copied().unwrap_or_default();
        let reserve = match purpose {
            Purpose::Have => self.for_writers,
            Purpose::Write => 0,
        };
        let all = of(Owner::All).saturating_sub(going.all);
        let theirs = of(Owner::Workspace(payer.workspace)).saturating_sub(going.workspace);
        let left = |given_back: usize| {
            let left = self
                .size
                .saturating_sub(all.saturating_sub(given_back) + reserve);
            if payer.account.is_none() {
                return left;
            }
            // A workspace may have three times as much as is left, which is three quarters of everything. So one
            // is never enough to close the server to the others. What it takes is also not left any more.
            (3 * left).saturating_sub(theirs.saturating_sub(given_back)) / 4
        };
        let mine = payer
            .account
            .map_or(0, |account| of(purpose.counts(account)));
        let mine = mine.saturating_sub(going.account);
        if mine.saturating_add(amount) <= left(0) {
            Ok(())
        } else if amount <= left(mine) {
            Err(Shortage::OfAccount)
        } else {
            Err(Shortage::OfAll)
        }
    }

    /// For something that is weighed from time to time, and is there whether it fits or not.
    pub(in crate::collab) fn weigh(&self, owners: Vec<Owner>, amount: usize) -> Load {
        let mut load = Load {
            ledger: self.clone(),
            owners,
            amount: 0,
        };
        load.set(amount);
        load
    }

    pub(super) fn size(&self) -> usize {
        self.size
    }

    /// What every account has, for whatever purpose.
    pub(super) fn accounts(&self) -> HashMap<UserId, usize> {
        let taken = self.lock();
        let accounts = taken.iter().filter_map(|(owner, amount)| match owner {
            Owner::Account(account) => Some((*account, *amount)),
            Owner::Writer(_) | Owner::Workspace(_) | Owner::All => None,
        });
        accounts.collect()
    }

    /// What of it counts when this one asks for more.
    pub(super) fn has(&self, payer: Payer, purpose: Purpose) -> usize {
        let owner = payer.account.map(|account| purpose.counts(account));
        owner.map_or(0, |owner| self.taken(owner))
    }

    pub(in crate::collab) fn taken(&self, owner: Owner) -> usize {
        self.lock().get(&owner).copied().unwrap_or_default()
    }

    /// Ready when something has been given back since this was called.
    pub(in crate::collab) fn freed(&self) -> OwnedNotified {
        Arc::clone(&self.freed).notified_owned()
    }

    /// Nothing that holds the lock can leave the map half changed, so a panic does not spoil it.
    fn lock(&self) -> MutexGuard<'_, Taken> {
        self.taken.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn change(taken: &mut Taken, owners: &[Owner], before: usize, after: usize) {
    for owner in owners {
        let amount = taken.entry(*owner).or_default();
        *amount = amount.saturating_sub(before).saturating_add(after);
        if *amount == 0 {
            taken.remove(owner);
        }
    }
}

/// An amount that counts until it is dropped.
#[derive(Debug)]
pub(in crate::collab) struct Load {
    ledger: Ledger,
    owners: Vec<Owner>,
    amount: usize,
}

impl Load {
    pub(in crate::collab) fn amount(&self) -> usize {
        self.amount
    }

    /// Counts this much from now on, whether it fits or not. Who comes next is refused.
    pub(in crate::collab) fn set(&mut self, amount: usize) {
        if amount == self.amount {
            return;
        }
        change(&mut self.ledger.lock(), &self.owners, self.amount, amount);
        if amount < self.amount {
            self.ledger.freed.notify_waiters();
        }
        self.amount = amount;
    }

    /// Takes what is counted for the same owners.
    pub(in crate::collab) fn merge(&mut self, mut other: Self) {
        debug_assert_eq!(self.owners, other.owners);
        self.amount += std::mem::take(&mut other.amount);
    }

    /// It counts for these from now on.
    pub(in crate::collab) fn hand_over(&mut self, owners: Vec<Owner>) {
        let mut taken = self.ledger.lock();
        change(&mut taken, &self.owners, self.amount, 0);
        change(&mut taken, &owners, 0, self.amount);
        drop(taken);
        self.owners = owners;
        self.ledger.freed.notify_waiters();
    }
}

impl Drop for Load {
    fn drop(&mut self) {
        self.set(0);
    }
}

#[cfg(test)]
#[path = "ledger_tests.rs"]
mod tests;
