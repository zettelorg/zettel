//! Where something is in the history of a page.

use uuid::Uuid;
use zettel_api::BodyPoint;

/// Which document of a page this is. It goes up when the page starts over with a new one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Generation(u32);

impl Generation {
    #[must_use]
    pub const fn new(number: u32) -> Self {
        Self(number)
    }

    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// The number of an entry in the log of one generation. The first is 1.
///
/// Numbers can be compared only within one room, which is one generation in one life of the server.
/// Whatever comes from outside is a [`Position`], which has no order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LogSeq(u32);

impl LogSeq {
    /// Before the first entry.
    pub const START: Self = Self(0);

    #[must_use]
    pub const fn new(number: u32) -> Self {
        Self(number)
    }

    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }

    /// The number that many entries later. Long before the numbers end, a page starts over.
    #[must_use]
    pub(crate) const fn plus(self, entries: u32) -> Self {
        Self(self.0.saturating_add(entries))
    }

    pub(crate) const fn before(self) -> Self {
        Self(self.0.saturating_sub(1))
    }

    /// Past this, the page takes no more edits until it has started over.
    pub(crate) const LAST_FOR_EDITS: Self = Self(u32::MAX - (1 << 20));
}

/// One start of the server. Only the newest may write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WriterEpoch(pub Uuid);

/// One entry of the log of a generation: its number, and who wrote it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogEntry {
    pub seq: LogSeq,
    pub writer: WriterEpoch,
}

/// A [`BodyPoint`], taken apart.
///
/// Two of them are equal or they are not. There is no order on purpose: after a backup was restored
/// the same number names another entry, so whether one position comes after another is a question
/// for the log, see [`LogView::catch_up`](crate::LogView::catch_up).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub generation: Generation,
    pub seq: LogSeq,
    /// Who wrote the entry `seq`.
    pub writer: WriterEpoch,
}

impl Position {
    #[must_use]
    pub fn new(generation: Generation, entry: LogEntry) -> Self {
        let LogEntry { seq, writer } = entry;
        Self {
            generation,
            seq,
            writer,
        }
    }
}

impl From<BodyPoint> for Position {
    fn from(point: BodyPoint) -> Self {
        let (generation, seq, writer) = point.parts();
        Self {
            generation: Generation(generation),
            seq: LogSeq(seq),
            writer: WriterEpoch(writer),
        }
    }
}

impl From<Position> for BodyPoint {
    fn from(position: Position) -> Self {
        Self::new(position.generation.0, position.seq.0, position.writer.0)
    }
}
