//! How many indexes are written at the same time, and the memory for that.
//!
//! A writer has a few threads, and joins small files into larger ones while nobody writes. So whoever has one keeps it
//! for a while. When somebody else wants one, or a page has to be loaded and there is no memory for it, whoever has
//! nothing to write gives theirs back, and whoever has a lot does so after each part.

use tokio::sync::{AcquireError, OwnedSemaphorePermit};

use crate::collab::{Job, Jobs};
use crate::places::Places;

const MIB: usize = 1 << 20;

/// How many writers there are at most.
pub(super) const WRITERS: usize = 8;

/// What a writer and the pages that it is given at once may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Size {
    /// What the writer collects before it writes a file.
    pub(super) writer: usize,
    /// How much text is read from the database at once.
    pub(super) text: usize,
}

impl Size {
    const USUAL: Self = Self {
        writer: zettel_index::WRITER_MEMORY,
        text: 16 * MIB,
    };
    /// For a server with little memory. Small parts take longer.
    const SMALL: Self = Self {
        writer: zettel_index::LEAST_WRITER_MEMORY,
        text: 2 * MIB,
    };

    /// All of it at its peak. A test measures it.
    pub(super) const fn takes(self) -> usize {
        self.writer * 2 + self.text * 4
    }

    /// The one for a server that has so much for all jobs. Something must be left for others.
    fn within(all: usize) -> Self {
        if Self::USUAL.takes() * 2 <= all {
            Self::USUAL
        } else {
            Self::SMALL
        }
    }
}

/// The places for writers, and the memory that all jobs of this server share.
#[derive(Debug, Clone)]
pub(super) struct WritersRoom {
    places: Places,
    /// `None` on a server that counts nothing.
    memory: Option<Jobs>,
    pub(super) size: Size,
}

/// The right to have a writer, until it is dropped.
#[derive(Debug)]
pub(super) struct Place {
    _place: OwnedSemaphorePermit,
    _memory: Option<Job>,
}

impl WritersRoom {
    pub(super) fn new(memory: Option<Jobs>) -> Self {
        let all = memory.as_ref().map(Jobs::size);
        Self {
            places: Places::new(WRITERS),
            size: all.map_or(Size::USUAL, Size::within),
            memory,
        }
    }

    /// A place, if there is one now, and the memory for it.
    pub(super) fn free(&self) -> Option<Place> {
        let place = self.places.take_free(1)?;
        let memory = match &self.memory {
            Some(memory) => Some(memory.claim_free(self.size.takes())?),
            None => None,
        };
        Some(Place {
            _place: place,
            _memory: memory,
        })
    }

    /// Waits for a place, in the order in which others came. **Whoever has one must not wait for another**: all who
    /// have one could do that, and none would ever get it.
    pub(super) async fn place(&self) -> Result<Place, AcquireError> {
        let place = self.places.take(1).await?;
        let memory = match &self.memory {
            Some(memory) => Some(memory.claim_bytes(self.size.takes()).await),
            None => None,
        };
        Ok(Place {
            _place: place,
            _memory: memory,
        })
    }

    /// Whether somebody waits for a place, or for memory.
    pub(super) fn is_wanted(&self) -> bool {
        self.places.are_wanted() || self.memory.as_ref().is_some_and(Jobs::are_wanted)
    }

    /// Ready when somebody does.
    pub(super) async fn wanted(&self) {
        let memory = async {
            match &self.memory {
                Some(memory) => memory.wanted().await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            () = self.places.wanted() => {}
            () = memory => {}
        }
    }
}

#[cfg(test)]
#[path = "room_tests.rs"]
mod tests;
