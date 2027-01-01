//! Sharing something that there is only so much of: memory, or places for sockets.
//!
//! There is one rule: **nobody may have more than what is left for everybody else.** Somebody alone gets a large
//! part. The more there are who want much, the less each of them gets, and whoever comes next still finds as
//! much as any of them has. A fixed share for each account would be too little for one and too much for a hundred.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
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

/// Everybody who has a page open, or waits for it. What it takes counts for each of them in even parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::collab) struct Party {
    pub(in crate::collab) workspace: WorkspaceId,
    /// Nobody is the server itself.
    pub(in crate::collab) accounts: Vec<UserId>,
}

impl From<Payer> for Party {
    fn from(Payer { workspace, account }: Payer) -> Self {
        let accounts = account.into_iter().collect();
        Self {
            workspace,
            accounts,
        }
    }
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

/// What somebody asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Need {
    /// Of a party, whoever has least. Nobody is kept from a page because somebody else is there who has much.
    pub(super) payer: Payer,
    purpose: Purpose,
    amount: usize,
    /// How many share it, and at least one.
    pub(super) among: usize,
}

impl Need {
    /// What each of them gets of it.
    pub(super) fn part(self) -> usize {
        self.amount.div_ceil(self.among)
    }
}

/// Whom a load counts for.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Owners {
    /// All of it for each of these.
    whole: Vec<Owner>,
    /// And an even part of it for each of these accounts.
    sharing: Vec<UserId>,
}

impl Owners {
    fn of(party: &Party, purpose: Purpose) -> Self {
        let mut whole = vec![Owner::All, Owner::Workspace(party.workspace)];
        if purpose == Purpose::Write {
            whole.extend(party.accounts.iter().copied().map(Owner::Writer));
        }
        Self {
            whole,
            sharing: party.accounts.clone(),
        }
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
    /// It can change, and then less can be there than is taken: whoever comes next waits until enough was given back.
    size: Arc<AtomicUsize>,
    has_reserve: bool,
    taken: Arc<Mutex<Taken>>,
    freed: Arc<Notify>,
}

impl Ledger {
    pub(in crate::collab) fn new(size: usize) -> Self {
        Self {
            size: Arc::new(size.into()),
            has_reserve: false,
            taken: Arc::default(),
            freed: Arc::default(),
        }
    }

    /// One that keeps a part for [`Purpose::Write`].
    pub(in crate::collab) fn with_reserve(size: usize) -> Self {
        Self {
            has_reserve: true,
            ..Self::new(size)
        }
    }

    /// There is so much from now on.
    pub(super) fn resize(&self, size: usize) {
        let before = self.size.swap(size, Ordering::Relaxed);
        if size > before {
            self.freed.notify_waiters();
        }
    }

    fn for_writers(&self) -> usize {
        if self.has_reserve { self.size() / 8 } else { 0 }
    }

    /// Takes so much, or nothing at all.
    pub(in crate::collab) fn take(
        &self,
        payer: Payer,
        purpose: Purpose,
        amount: usize,
    ) -> Result<Load, Shortage> {
        self.take_among(&payer.into(), purpose, amount)
    }

    /// The same for all of these together.
    pub(in crate::collab) fn take_among(
        &self,
        party: &Party,
        purpose: Purpose,
        amount: usize,
    ) -> Result<Load, Shortage> {
        // One lock for asking and taking: many ask at the same moment.
        let mut taken = self.lock();
        let need = need(&taken, party, purpose, amount);
        self.check(&taken, need, Amounts::default())?;
        let owners = Owners::of(party, purpose);
        change(&mut taken, &owners, 0, amount);
        drop(taken);
        Ok(Load {
            ledger: self.clone(),
            owners,
            amount,
        })
    }

    pub(super) fn need(&self, party: &Party, purpose: Purpose, amount: usize) -> Need {
        need(&self.lock(), party, purpose, amount)
    }

    /// Whether that can be taken once these amounts are given back.
    pub(super) fn would_fit(&self, need: Need, going: Amounts) -> Result<(), Shortage> {
        self.check(&self.lock(), need, going)
    }

    /// Whether so much is there now.
    pub(in crate::collab) fn has_room(
        &self,
        payer: Payer,
        purpose: Purpose,
        amount: usize,
    ) -> bool {
        let taken = self.lock();
        let need = need(&taken, &payer.into(), purpose, amount);
        self.check(&taken, need, Amounts::default()).is_ok()
    }

    /// The most that there is at once if nobody has anything else, however many share it.
    pub(in crate::collab) fn most(&self) -> usize {
        3 * self.size().saturating_sub(self.for_writers()) / 4
    }

    fn check(&self, taken: &Taken, need: Need, going: Amounts) -> Result<(), Shortage> {
        let of = |owner| taken.get(&owner).copied().unwrap_or_default();
        let Need { payer, purpose, .. } = need;
        let reserve = match purpose {
            Purpose::Have => self.for_writers(),
            Purpose::Write => 0,
        };
        let all = of(Owner::All).saturating_sub(going.all);
        let theirs = of(Owner::Workspace(payer.workspace)).saturating_sub(going.workspace);
        // As if those who share it had taken their parts one after the other, and this were the last one.
        let of_others = need.amount - need.part();
        let left = |given_back: usize| {
            let left = self
                .size()
                .saturating_sub(all.saturating_sub(given_back) + reserve);
            let left = if payer.account.is_none() {
                left
            } else {
                // A workspace may have three times as much as is left, which is three quarters of everything. So one
                // is never enough to close the server to the others. What it takes is also not left any more.
                (3 * left).saturating_sub(theirs.saturating_sub(given_back)) / 4
            };
            left.checked_sub(of_others)
        };
        let mine = payer
            .account
            .map_or(0, |account| of(purpose.counts(account)));
        let mine = mine.saturating_sub(going.account);
        let fits = |mine: usize, left: Option<usize>| {
            left.is_some_and(|left| mine.saturating_add(need.part()) <= left)
        };
        if fits(mine, left(0)) {
            Ok(())
        } else if fits(0, left(mine)) {
            Err(Shortage::OfAccount)
        } else {
            Err(Shortage::OfAll)
        }
    }

    /// For something that is weighed from time to time, and is there whether it fits or not.
    pub(in crate::collab) fn weigh(&self, owners: Vec<Owner>, amount: usize) -> Load {
        let mut load = Load {
            ledger: self.clone(),
            owners: Owners {
                whole: owners,
                sharing: Vec::new(),
            },
            amount: 0,
        };
        load.set(amount);
        load
    }

    pub(super) fn size(&self) -> usize {
        self.size.load(Ordering::Relaxed)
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

    #[cfg(test)]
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

fn need(taken: &Taken, party: &Party, purpose: Purpose, amount: usize) -> Need {
    let of = |account| taken.get(&purpose.counts(account)).copied();
    let accounts = party.accounts.iter().copied();
    let least = accounts.min_by_key(|account| of(*account).unwrap_or_default());
    Need {
        payer: Payer {
            workspace: party.workspace,
            account: least,
        },
        purpose,
        amount,
        among: party.accounts.len().max(1),
    }
}

fn change(taken: &mut Taken, owners: &Owners, before: usize, after: usize) {
    let mut count = |owner, before, after| {
        let amount = taken.entry(owner).or_default();
        *amount = amount.saturating_sub(before).saturating_add(after);
        if *amount == 0 {
            taken.remove(&owner);
        }
    };
    for owner in &owners.whole {
        count(*owner, before, after);
    }
    let among = owners.sharing.len().max(1);
    for account in &owners.sharing {
        let account = Owner::Account(*account);
        count(account, before.div_ceil(among), after.div_ceil(among));
    }
}

/// An amount that counts until it is dropped.
#[derive(Debug)]
pub(in crate::collab) struct Load {
    ledger: Ledger,
    owners: Owners,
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

    /// Counts more from now on, if there is so much for those who have it. `false`: it stays as it is.
    pub(in crate::collab) fn grow_to(&mut self, workspace: WorkspaceId, amount: usize) -> bool {
        let more = amount.saturating_sub(self.amount);
        let mut taken = self.ledger.lock();
        let party = Party {
            workspace,
            accounts: self.owners.sharing.clone(),
        };
        let need = need(&taken, &party, Purpose::Have, more);
        let fits = self.ledger.check(&taken, need, Amounts::default()).is_ok();
        if fits {
            change(&mut taken, &self.owners, self.amount, amount);
            drop(taken);
            self.amount = amount;
        }
        fits
    }

    /// Whether one of those who share it could take their part now if they did not have it.
    pub(in crate::collab) fn could_take_part(&self, payer: Payer) -> bool {
        let part = self.amount.div_ceil(self.owners.sharing.len().max(1));
        let theirs = Amounts {
            account: part,
            workspace: part,
            all: part,
        };
        let taken = self.ledger.lock();
        let need = need(&taken, &payer.into(), Purpose::Have, part);
        self.ledger.check(&taken, need, theirs).is_ok()
    }

    /// From now on it counts for these accounts in even parts, instead of those who had it before.
    pub(in crate::collab) fn share_among(&mut self, accounts: &[UserId]) {
        let mut taken = self.ledger.lock();
        change(&mut taken, &self.owners, self.amount, 0);
        self.owners.sharing = accounts.to_vec();
        change(&mut taken, &self.owners, 0, self.amount);
        drop(taken);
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
