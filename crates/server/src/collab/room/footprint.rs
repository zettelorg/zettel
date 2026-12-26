//! The memory that a page takes for as long as it is open, and because of whom.
//!
//! What was there counts for everybody who has the page open, in even parts, and when the last ones leave, still for
//! them. What is written while it is open counts for whoever writes it, also when they have left. So:
//!
//! - **Nobody uses up what others have by filling their pages.**
//! - **Nobody gets small by opening pages of others:** each one adds its part. They get smaller only if others open
//!   their pages, who then have the rest.
//! - **Nobody makes others large by leaving, or small by coming, beyond what those have open themselves.** At most a
//!   page counts for somebody as if they had it alone, and the sum of all parts is always the whole page.
//! - The page of a team is a small thing for each of them, as it should be: of all pages, it is the one that the
//!   most people would miss.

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
    /// What was claimed for these accounts together, before the page is there.
    pub(super) fn among(accounts: &[UserId], bytes: usize) -> Self {
        let mut shares = Self::default();
        shares.add(accounts, bytes);
        shares
    }

    pub(in crate::collab) fn all(&self) -> usize {
        self.all
    }

    pub(in crate::collab) fn of(&self, account: UserId) -> usize {
        self.accounts.get(&account).copied().unwrap_or_default()
    }

    pub(in crate::collab) fn accounts(&self) -> impl Iterator<Item = (UserId, usize)> {
        self.accounts.iter().map(|(who, bytes)| (*who, *bytes))
    }

    /// So much for all of these together.
    fn add(&mut self, accounts: &[UserId], bytes: usize) {
        self.all += bytes;
        for account in accounts {
            *self.accounts.entry(*account).or_default() += bytes.div_ceil(accounts.len());
        }
    }
}

#[derive(Debug)]
pub(super) struct Footprint {
    ledger: Ledger,
    handle: Arc<Handle>,
    /// Those who have it open, or had it last.
    keepers: Vec<UserId>,
    /// The document as it was when it was loaded or weighed last, and the room.
    kept: Load,
    /// How much of that is the document.
    document: usize,
    written: BTreeMap<UserId, Load>,
    /// What the room had said it has grown by, when that was counted last.
    grown: usize,
}

impl Footprint {
    /// `kept` was claimed for those who wait for the page, and has room for a document of this weight.
    pub(super) fn new(ledger: Ledger, handle: Arc<Handle>, kept: Load, document: usize) -> Self {
        let mut footprint = Self {
            ledger,
            keepers: Vec::new(),
            handle,
            kept,
            document,
            written: BTreeMap::new(),
            grown: 0,
        };
        footprint.look_who_is_there();
        footprint.publish();
        footprint
    }

    /// What the document takes, with everything that was written since it was weighed.
    pub(super) fn document(&self) -> usize {
        let written = self.written.values().map(Load::amount);
        self.document + written.sum::<usize>()
    }

    /// Divides what was there among those who have the page open now.
    pub(super) fn look_who_is_there(&mut self) {
        let there = self.handle.people();
        if !there.is_empty() && there != self.keepers {
            self.kept.share_among(&there);
            self.keepers = there;
            self.publish();
        }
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
            let payer = Payer {
                workspace: self.handle.body.workspace_id(),
                account: Some(author),
            };
            let owners = payer.owners(Purpose::Write);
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
        shares.add(&self.keepers, self.kept.amount());
        for (author, theirs) in &self.written {
            shares.add(&[*author], theirs.amount());
        }
        *self.handle.shares() = shares;
    }
}
