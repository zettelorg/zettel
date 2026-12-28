//! The memory that a document takes.
//!
//! It has little to do with the bytes that are stored. A page of long lines takes six times as much, and one of
//! single letters twenty times. What costs is each thing that can be pointed at: a block, its text, each of
//! its attributes, and each piece of text that was typed at another place than the one before it.

use super::snapshot::Stored;
use super::update::{Deletion, Holds, Id, Notes, Place, Step, walk};

/// What one of these things takes, with what the engine remembers about it and what the allocator adds. In a
/// document that was read it is 280 bytes, and 340 in one that has grown while it was open. A test measures it.
pub(crate) const PER_THING: usize = 360;
/// A document with nothing in it.
const EMPTY: usize = 4 << 10;

/// What an update adds to a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpdateWeight {
    /// The memory that it takes there.
    pub bytes: usize,
    /// Whether it brings anything new. One that only deletes leaves less to read.
    pub adds: bool,
}

#[derive(Debug, Default)]
struct Count {
    adds: bool,
    things: usize,
    deletions: usize,
    next: Id,
}

impl<'a> Notes<'a> for Count {
    fn section(&mut self, client: u64, start: u64) {
        self.next = Id {
            client,
            clock: start,
        };
    }

    fn step(&mut self, step: Step<'a>) {
        let id = self.next;
        self.adds |= !matches!(step.holds, Holds::Gap | Holds::Nothing);
        self.next.clock += step.len;
        // What somebody types one letter after the other becomes one piece.
        let before = Id {
            clock: id.clock.wrapping_sub(1),
            ..id
        };
        let is_text = matches!(step.holds, Holds::Text(_));
        let left = match step.place {
            Place::Beside { left, .. } => left,
            Place::Root | Place::In(_) | Place::Attribute(..) | Place::Nowhere => None,
        };
        if !is_text || left != Some(before) {
            self.things += 1;
        }
    }

    fn deletion(&mut self, _: Deletion) {
        self.deletions += 1;
    }
}

/// Counts without keeping anything, so it takes little time and next to no memory.
fn count(bytes: &[u8]) -> Option<Count> {
    let mut count = Count::default();
    walk(bytes, usize::MAX, &mut count).ok()?;
    Some(count)
}

/// The memory that a document takes more once this update is in it. Rather too much than too little: a letter that
/// is deleted from the middle of a text leaves three things of one, and most of what is deleted leaves none.
/// `None` if this is no update.
#[must_use]
pub fn weigh_update(update: &[u8]) -> Option<UpdateWeight> {
    let Count {
        things,
        deletions,
        adds,
        ..
    } = count(update)?;
    Some(UpdateWeight {
        bytes: update.len() + (things + 2 * deletions) * PER_THING,
        adds,
    })
}

/// The memory that a document takes which is written down like this, in one piece.
#[must_use]
pub fn weigh_document(document: &[u8]) -> Option<usize> {
    // What was deleted is among the things.
    Some(EMPTY + document.len() + count(document)?.things * PER_THING)
}

/// The memory that a document takes when it is loaded from this. Too much for one with a long log, of which much
/// has become one piece or is gone.
#[must_use]
pub fn weigh_stored(stored: &Stored<'_>) -> Option<usize> {
    let snapshot = stored.snapshot.map_or(Some(EMPTY), weigh_document)?;
    let log = stored
        .log
        .iter()
        .map(|update| Some(weigh_update(update)?.bytes));
    log.sum::<Option<usize>>().map(|log| snapshot + log)
}
