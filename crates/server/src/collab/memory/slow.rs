//! Clients that take their time to read something large, which stays in memory until they have.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio_util::sync::CancellationToken;

use super::ledger::{Amounts, Payer};
use super::making_way::{Candidate, who_goes};
use crate::collab::now;

/// What a client has this long to read, others do not wait for.
const PATIENCE: Duration = Duration::from_secs(5);
/// Less than this is not worth it.
const LARGE: usize = 256 << 10;

#[derive(Debug)]
struct Reader {
    payer: Payer,
    amount: usize,
    since: std::time::Instant,
    cut: CancellationToken,
}

type Readers = BTreeMap<u64, Reader>;

/// Everybody who is reading something large at the moment.
#[derive(Debug, Clone, Default)]
pub(in crate::collab) struct SlowReaders(Arc<Mutex<Readers>>);

/// Somebody reads, until this is dropped.
#[derive(Debug)]
pub(in crate::collab) struct Reading {
    id: u64,
    readers: SlowReaders,
}

impl Drop for Reading {
    fn drop(&mut self) {
        self.readers.lock().remove(&self.id);
    }
}

impl SlowReaders {
    /// Nothing that holds the lock can leave the map half changed, so a panic does not spoil it.
    fn lock(&self) -> MutexGuard<'_, Readers> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `id` is that of the socket, which writes one thing after another. If it is `cut`, it ends.
    pub(in crate::collab) fn reads(
        &self,
        id: u64,
        payer: Payer,
        amount: usize,
        cut: &CancellationToken,
    ) -> Option<Reading> {
        if amount < LARGE {
            return None;
        }
        let reader = Reader {
            payer,
            amount,
            since: now(),
            cut: cut.clone(),
        };
        self.lock().insert(id, reader);
        let readers = self.clone();
        Some(Reading { id, readers })
    }

    /// Cuts off those who have had time enough, if it `fits` then. Nobody is cut off because of another tab of
    /// their own: with a slow connection, all of them are slow.
    pub(super) fn cut(&self, payer: Payer, fits: impl Fn(Amounts) -> bool) {
        let mut readers = self.lock();
        let now = now();
        let slow = readers.iter().filter(|(_, reader)| {
            now.saturating_duration_since(reader.since) >= PATIENCE
                && reader.payer.account != payer.account
        });
        let slow = slow.map(|(id, reader)| {
            let is_here = reader.payer.workspace == payer.workspace;
            Candidate {
                who: *id,
                since: reader.since,
                amounts: Amounts {
                    account: 0,
                    workspace: if is_here { reader.amount } else { 0 },
                    all: reader.amount,
                },
                is_going: reader.cut.is_cancelled(),
            }
        });
        for id in who_goes(slow.collect(), fits).into_iter().flatten() {
            if let Some(reader) = readers.get_mut(&id) {
                reader.cut.cancel();
            }
        }
    }
}
