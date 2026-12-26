//! The accounts whose edits a room has or had: what they may do here, and what the room holds because of
//! them.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use zettel_api::{PageId, UserId};
use zettel_collab::{Allowance, SaveSlot};

use crate::collab::budgets::Budgets;
use crate::collab::memory::Load;

/// What an entry of the log takes there, beside its bytes.
const PER_ENTRY: usize = 64;
const KIB: usize = 1 << 10;

#[derive(Debug)]
struct Account {
    /// How many sockets they have here.
    peers: usize,
    allowance: Allowance,
    /// When they may do more again.
    until: Option<Instant>,
    /// What waits to be saved because of them.
    unsaved: Load,
    /// Whether there may be something.
    is_waiting: bool,
    /// Bytes for the log that are less than what is counted at once.
    rest: usize,
}

#[derive(Debug)]
pub(super) struct Accounts {
    page: PageId,
    slot: Arc<SaveSlot>,
    accounts: BTreeMap<UserId, Account>,
}

impl Accounts {
    pub(super) fn new(page: PageId, slot: Arc<SaveSlot>) -> Self {
        Self {
            page,
            slot,
            accounts: BTreeMap::new(),
        }
    }

    fn account(&mut self, user: UserId, budgets: &Budgets) -> &mut Account {
        self.accounts.entry(user).or_insert_with(|| Account {
            peers: 0,
            allowance: Allowance::Everything,
            until: None,
            unsaved: budgets.account_load(user),
            is_waiting: false,
            rest: 0,
        })
    }

    pub(super) fn come(&mut self, user: UserId, budgets: &Budgets) {
        self.account(user, budgets).peers += 1;
    }

    pub(super) fn go(&mut self, user: UserId) {
        if let Some(account) = self.accounts.get_mut(&user) {
            account.peers = account.peers.saturating_sub(1);
        }
    }

    /// Counts a frame against what an account may add to all logs. `false`: that is used up. Cursors are
    /// counted too, though they are in no log: they cost much the same.
    pub(super) fn log(
        &mut self,
        user: UserId,
        bytes: usize,
        budgets: &Budgets,
        now: Instant,
    ) -> bool {
        let account = self.account(user, budgets);
        let bytes = account.rest + bytes + PER_ENTRY;
        account.rest = bytes % KIB;
        account.is_waiting = true;
        let kib = u32::try_from(bytes / KIB).unwrap_or(u32::MAX);
        kib == 0 || budgets.log(user, kib, now)
    }

    /// What an account may do here now.
    pub(super) fn allowance(&self, user: UserId) -> Allowance {
        let account = self.accounts.get(&user);
        account.map_or(Allowance::Everything, |account| account.allowance)
    }

    /// Everybody whose allowance is another one now.
    pub(super) fn changed(&mut self, budgets: &Budgets, now: Instant) -> Vec<(UserId, Allowance)> {
        let mut changed = Vec::new();
        for (user, account) in &mut self.accounts {
            let (allowance, until) = budgets.allowance(*user, self.page, now);
            account.until = until;
            if std::mem::replace(&mut account.allowance, allowance) != allowance {
                changed.push((*user, allowance));
            }
        }
        changed
    }

    /// When to look at that again, though nothing happens.
    pub(super) fn next_change(&self) -> Option<Instant> {
        self.accounts
            .values()
            .filter_map(|account| account.until)
            .min()
    }

    /// Weighs what waits because of each account, and forgets those who have gone and left nothing.
    pub(super) fn weigh(&mut self) {
        for (user, account) in &mut self.accounts {
            if account.is_waiting {
                let bytes = self.slot.unsaved_of(*user).bytes;
                account.unsaved.set(bytes);
                account.is_waiting = bytes > 0;
            }
        }
        self.accounts
            .retain(|_, account| account.peers > 0 || account.is_waiting);
    }
}
