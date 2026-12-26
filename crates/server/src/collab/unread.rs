//! A document that several people get, for as long as somebody has not read it.
//!
//! All of them get the same bytes, which are in memory once. So they count once for the server and the workspace, and
//! in even parts for those who still read them. For whoever has read them they count no more: somebody who takes
//! minutes for that does so at their own expense, or others could not even type meanwhile.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use axum::body::Bytes;
use tokio_util::sync::CancellationToken;

use super::memory::{Load, Payer};

/// The last document that a room has handed out.
#[derive(Debug, Default)]
pub(super) struct Unread(Weak<Handout>);

#[derive(Debug)]
struct Handout {
    frame: Bytes,
    readers: Mutex<Readers>,
}

#[derive(Debug)]
struct Readers {
    load: Load,
    there: BTreeMap<u64, Reader>,
    next_id: u64,
}

#[derive(Debug)]
struct Reader {
    payer: Payer,
    /// Ends the socket.
    cut: CancellationToken,
}

/// Somebody has it to read, until this is dropped.
#[derive(Debug)]
pub(super) struct Part {
    handout: Arc<Handout>,
    id: u64,
}

impl Unread {
    /// `claimed` is enough for all of it, as if nobody else read it. What of that is not needed is given back.
    pub(super) fn hand_out(
        &mut self,
        frame: &Bytes,
        payer: Payer,
        mut claimed: Load,
        cut: &CancellationToken,
    ) -> Part {
        let is_it =
            |old: &Bytes| old.as_ptr().addr() == frame.as_ptr().addr() && old.len() == frame.len();
        let known = self.0.upgrade().filter(|known| is_it(&known.frame));
        let handout = known.unwrap_or_else(|| {
            claimed.set(frame.len());
            let readers = Readers {
                load: claimed,
                there: BTreeMap::new(),
                next_id: 0,
            };
            let new = Arc::new(Handout {
                frame: frame.clone(),
                readers: Mutex::new(readers),
            });
            self.0 = Arc::downgrade(&new);
            new
        });
        let reader = Reader {
            payer,
            cut: cut.clone(),
        };
        let id = handout.lock().come(reader);
        Part { handout, id }
    }
}

impl Handout {
    /// Nothing that holds the lock can leave the readers half changed, so a panic does not spoil them.
    fn lock(&self) -> MutexGuard<'_, Readers> {
        self.readers.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Readers {
    fn come(&mut self, reader: Reader) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.there.insert(id, reader);
        self.divide();
        id
    }

    /// Everybody else has more of it now. Returns how to cut off those for whom that is more than they could take.
    fn go(&mut self, id: u64) -> Vec<CancellationToken> {
        self.there.remove(&id);
        self.divide();
        let has_too_much = |reader: &&Reader| !self.load.could_take_part(reader.payer);
        let slow = self.there.values().filter(has_too_much);
        slow.map(|reader| reader.cut.clone()).collect()
    }

    fn divide(&mut self) {
        let readers = self.there.values();
        let mut accounts: Vec<_> = readers.filter_map(|reader| reader.payer.account).collect();
        accounts.sort_unstable();
        accounts.dedup();
        self.load.share_among(&accounts);
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        let slow = self.handout.lock().go(self.id);
        // Without the lock: whoever hears of it drops their part.
        slow.iter().for_each(CancellationToken::cancel);
    }
}
