//! The memory that a page takes for as long as it is open, and because of whom.
//!
//! What was there counts for somebody who has the page open: at first whoever opened it, and when they leave,
//! somebody who stays. What is written counts for whoever writes it, also when they have left. So nobody can use up
//! what others have by filling their pages.

use std::collections::BTreeMap;
use std::sync::Arc;

use zettel_api::UserId;

use crate::collab::memory::{Ledger, Load, Payer, Purpose};
use crate::collab::registry::Handle;

/// What each account has of it, for whoever asks from outside.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(in crate::collab) struct Shares {
    all: usize,
    accounts: BTreeMap<UserId, usize>,
}

impl Shares {
    pub(in crate::collab) fn all(&self) -> usize {
        self.all
    }

    pub(in crate::collab) fn of(&self, account: UserId) -> usize {
        self.accounts.get(&account).copied().unwrap_or_default()
    }

    /// Who has most of it.
    pub(in crate::collab) fn largest(&self) -> Option<(UserId, usize)> {
        let accounts = self
            .accounts
            .iter()
            .map(|(account, bytes)| (*account, *bytes));
        accounts.max_by_key(|(_, bytes)| *bytes)
    }

    fn add(&mut self, account: Option<UserId>, bytes: usize) {
        self.all += bytes;
        if let Some(account) = account {
            *self.accounts.entry(account).or_default() += bytes;
        }
    }
}

#[derive(Debug)]
pub(super) struct Footprint {
    ledger: Ledger,
    handle: Arc<Handle>,
    keeper: Option<UserId>,
    /// The document as it was when it was loaded or weighed last, and the room.
    kept: Load,
    /// How much of that is the document.
    document: usize,
    written: BTreeMap<UserId, Load>,
    /// What the room had said it has grown by, when that was counted last.
    grown: usize,
}

impl Footprint {
    /// `kept` was claimed for whoever opens the page, and has room for a document of this weight.
    pub(super) fn new(ledger: Ledger, handle: Arc<Handle>, kept: Load, document: usize) -> Self {
        let footprint = Self {
            ledger,
            keeper: handle.opener,
            handle,
            kept,
            document,
            written: BTreeMap::new(),
            grown: 0,
        };
        footprint.publish();
        footprint
    }

    fn payer(&self, account: Option<UserId>) -> Payer {
        Payer {
            workspace: self.handle.body.workspace_id(),
            account,
        }
    }

    pub(super) fn keeper(&self) -> Option<UserId> {
        self.keeper
    }

    /// What the document takes, with everything that was written since it was weighed.
    pub(super) fn document(&self) -> usize {
        let written = self.written.values().map(Load::amount);
        self.document + written.sum::<usize>()
    }

    /// Somebody else has the page open, and whoever it counted for has not.
    pub(super) fn hand_over(&mut self, to: UserId) {
        self.keeper = Some(to);
        let owners = self.payer(self.keeper).owners(Purpose::Have);
        self.kept.hand_over(owners);
        self.publish();
    }

    /// The document has `grown` by this since the room was opened. What is new was written by `author`, or by the
    /// server itself.
    pub(super) fn grow(&mut self, grown: usize, author: Option<UserId>) {
        let more = grown.saturating_sub(self.grown);
        if more == 0 {
            return;
        }
        self.grown = grown;
        if let Some(author) = author {
            let owners = self.payer(Some(author)).owners(Purpose::Write);
            let empty = || self.ledger.weigh(owners, 0);
            let theirs = self.written.entry(author).or_insert_with(empty);
            theirs.set(theirs.amount() + more);
        } else {
            self.keep(self.document + more, self.rest());
        }
        self.publish();
    }

    /// The document has this weight, and what was counted until now was a guess. Everybody's part of it changes in
    /// the same way.
    pub(super) fn weighed(&mut self, weight: usize) {
        let before = self.document();
        if weight >= before {
            self.keep(self.document + (weight - before), self.rest());
        } else {
            let scaled = |part: usize| {
                let scaled = part as u128 * weight as u128 / before as u128;
                usize::try_from(scaled).unwrap_or(part)
            };
            self.written.retain(|_, theirs| {
                theirs.set(scaled(theirs.amount()));
                theirs.amount() > 0
            });
            self.keep(scaled(self.document), self.rest());
        }
        self.publish();
    }

    /// What the room takes without the document.
    pub(super) fn set_rest(&mut self, bytes: usize) {
        if bytes != self.rest() {
            self.keep(self.document, bytes);
            self.publish();
        }
    }

    fn rest(&self) -> usize {
        self.kept.amount().saturating_sub(self.document)
    }

    fn keep(&mut self, document: usize, rest: usize) {
        self.document = document;
        self.kept.set(document + rest);
    }

    fn publish(&self) {
        let mut shares = Shares::default();
        shares.add(self.keeper, self.kept.amount());
        for (author, theirs) in &self.written {
            shares.add(Some(*author), theirs.amount());
        }
        *self.handle.shares() = shares;
    }
}
