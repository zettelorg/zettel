//! What small updates make the server do.
//!
//! An update of ten bytes can need the whole page read. That is right when it happens now and then, and
//! somebody who does it all day keeps a thread busy. So the work counts against the account that causes
//! it, in the bytes that are gone through, and goes away with time.

use std::collections::BTreeMap;
use std::time::Instant;

use zettel_api::UserId;
use zettel_doc::engine::Pays;

use super::LARGE_FRAME;
use super::io::Output;
use crate::policy::Policy;

#[derive(Debug, Default)]
pub(crate) struct Work(BTreeMap<UserId, (usize, Instant)>);

impl Work {
    pub(crate) fn add(&mut self, account: UserId, bytes: usize, now: Instant, policy: &Policy) {
        let left = self.of(account, now, policy);
        self.0.insert(account, (left.saturating_add(bytes), now));
        // Whoever has nothing left is not kept.
        let done: Vec<_> = self.0.keys().copied().collect();
        let done = done.into_iter();
        for account in done
            .filter(|account| self.of(*account, now, policy) == 0)
            .collect::<Vec<_>>()
        {
            self.0.remove(&account);
        }
    }

    fn of(&self, account: UserId, now: Instant, policy: &Policy) -> usize {
        let Some((bytes, since)) = self.0.get(&account) else {
            return 0;
        };
        let passed = now.saturating_duration_since(*since).as_millis();
        let time = policy.work_time.as_millis().max(1);
        let gone = passed.saturating_mul(policy.work_bytes as u128) / time;
        bytes.saturating_sub(usize::try_from(gone).unwrap_or(usize::MAX))
    }

    /// Whether this account has to wait until it may send more.
    pub(crate) fn is_too_much(&self, account: UserId, now: Instant, policy: &Policy) -> bool {
        self.of(account, now, policy) > policy.work_bytes
    }

    /// The memory that this takes.
    pub(crate) fn held(&self) -> usize {
        self.0.len() * 2 * size_of::<(UserId, usize, Instant)>()
    }
}

/// An account that is charged for what it makes the server read.
pub(super) struct Payer<'a> {
    pub(super) account: UserId,
    pub(super) work: &'a mut Work,
    pub(super) policy: &'a Policy,
    pub(super) now: Instant,
    pub(super) out: &'a mut Vec<Output>,
}

impl<'a> Payer<'a> {
    /// Counts what a small update has made the server read.
    pub(super) fn charge(&mut self, bytes: usize) {
        if bytes == 0 {
            return;
        }
        self.work.add(self.account, bytes, self.now, self.policy);
        if bytes > LARGE_FRAME {
            let account = self.account;
            self.out.push(Output::Repeated { account, bytes });
        }
    }

    fn has_to_wait(&self) -> bool {
        self.work.is_too_much(self.account, self.now, self.policy)
    }

    /// For each time the document is read for an update of this account, which has so many bytes.
    pub(super) fn for_looks(self, document_bytes: usize) -> ForLooks<'a> {
        ForLooks {
            payer: self,
            document_bytes,
        }
    }
}

/// Pays for the looks at a document that an update makes necessary: each is charged as the whole
/// document before it is taken, and none is taken once the account has to wait.
pub(crate) struct ForLooks<'a> {
    payer: Payer<'a>,
    document_bytes: usize,
}

impl Pays for ForLooks<'_> {
    fn look(&mut self) -> Option<()> {
        if self.payer.has_to_wait() {
            return None;
        }
        self.payer.charge(self.document_bytes);
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use uuid::Uuid;

    use super::*;

    #[test]
    fn work_goes_away_with_time_and_is_nobody_elses() {
        let policy = Policy {
            work_bytes: 1_000,
            work_time: Duration::from_secs(10),
            ..Policy::default()
        };
        let (ana, bob) = (UserId(Uuid::from_u128(1)), UserId(Uuid::from_u128(2)));
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut work = Work::default();
        work.add(ana, 1_000, start, &policy);
        assert!(!work.is_too_much(ana, start, &policy));
        work.add(ana, 500, start, &policy);
        assert!(work.is_too_much(ana, start, &policy));
        assert!(!work.is_too_much(bob, start, &policy));
        assert!(work.is_too_much(ana, at(4), &policy));
        assert!(!work.is_too_much(ana, at(5), &policy));
        // What is left goes on counting.
        work.add(ana, 100, at(5), &policy);
        assert!(work.is_too_much(ana, at(5), &policy));
        assert_eq!(work.of(ana, at(10), &policy), 600);
        work.add(bob, 1, at(100), &policy);
        assert_eq!(work.0.len(), 1);
    }
}
