//! How a browser that comes back is brought up to date.

use zettel_api::BodyPoint;

use crate::position::{Generation, LogEntry, LogSeq, Position, WriterEpoch};

/// What a Document says about the point the browser came with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum History {
    /// It came without one.
    NothingToSay,
    /// The server's log never had that entry: a backup was restored, and the browser holds text
    /// that was "Saved" and is gone here.
    Restored,
    /// The entry was cleaned away, so the browser has to compare what it holds itself.
    NotKnown,
}

impl History {
    pub(crate) const fn code(self) -> u64 {
        match self {
            Self::NothingToSay => 0,
            Self::Restored => 1,
            Self::NotKnown => 2,
        }
    }

    pub(crate) fn from_code(code: u64) -> Option<Self> {
        [Self::NothingToSay, Self::Restored, Self::NotKnown]
            .into_iter()
            .find(|history| history.code() == code)
    }
}

/// What the browser gets first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatchUp {
    /// Every entry of the log after this one, its own included.
    After(LogSeq),
    /// The whole document, as a difference to what it has.
    Document(History),
    /// Nothing: the page has started over since, and the socket is closed.
    OtherGeneration,
}

/// What the database has around the entry that a point names, read in one transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogView {
    pub generation: Generation,
    /// The last entry there is, whether in the log or in the snapshot.
    pub last: LogSeq,
    /// The last entry that is in the snapshot.
    pub snapshot: LogEntry,
    /// Who wrote the entry the point names, if its row is there.
    pub entry: Option<WriterEpoch>,
    /// Whether all rows after that entry are there.
    pub rest_is_there: bool,
}

impl LogView {
    /// Decides by the point the browser came with.
    ///
    /// Only the log can tell whether a point is known: the entry has to be there *and* be written by
    /// the same server. A number alone may name an entry of a timeline that a restored backup has
    /// forgotten.
    #[must_use]
    pub fn catch_up(&self, point: Option<BodyPoint>) -> CatchUp {
        let Some(point) = point.map(Position::from) else {
            return CatchUp::Document(History::NothingToSay);
        };
        if point.generation != self.generation {
            return CatchUp::OtherGeneration;
        }
        let is_snapshot = point.seq == self.snapshot.seq;
        let at_snapshot = is_snapshot.then_some(self.snapshot.writer);
        match self.entry.or(at_snapshot) {
            Some(writer) if writer != point.writer => CatchUp::Document(History::Restored),
            Some(_) if self.rest_is_there => CatchUp::After(point.seq),
            None if point.seq > self.last => CatchUp::Document(History::Restored),
            Some(_) | None => CatchUp::Document(History::NotKnown),
        }
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    const OURS: WriterEpoch = WriterEpoch(Uuid::from_u128(1));
    const FORGOTTEN: WriterEpoch = WriterEpoch(Uuid::from_u128(2));

    fn view() -> LogView {
        LogView {
            generation: Generation::new(3),
            last: LogSeq::new(20),
            snapshot: LogEntry {
                seq: LogSeq::new(10),
                writer: OURS,
            },
            entry: None,
            rest_is_there: true,
        }
    }

    fn point(seq: u32, writer: WriterEpoch) -> Option<BodyPoint> {
        let seq = LogSeq::new(seq);
        let generation = Generation::new(3);
        Some(
            Position {
                generation,
                seq,
                writer,
            }
            .into(),
        )
    }

    #[test]
    fn no_point_gets_the_document_and_nothing_to_worry_about() {
        let start = CatchUp::Document(History::NothingToSay);
        assert_eq!(view().catch_up(None), start);
    }

    #[test]
    fn a_known_point_gets_the_entries_after_it() {
        let view = LogView {
            entry: Some(OURS),
            ..view()
        };
        let after = CatchUp::After(LogSeq::new(15));
        assert_eq!(view.catch_up(point(15, OURS)), after);
    }

    #[test]
    fn the_end_of_the_snapshot_is_known_without_its_row() {
        let after = CatchUp::After(LogSeq::new(10));
        assert_eq!(view().catch_up(point(10, OURS)), after);
        let restored = CatchUp::Document(History::Restored);
        assert_eq!(view().catch_up(point(10, FORGOTTEN)), restored);
    }

    #[test]
    fn a_point_past_the_end_was_forgotten_by_a_backup() {
        let restored = CatchUp::Document(History::Restored);
        assert_eq!(view().catch_up(point(21, OURS)), restored);
    }

    #[test]
    fn the_same_number_from_another_life_is_another_entry() {
        let view = LogView {
            entry: Some(OURS),
            ..view()
        };
        let restored = CatchUp::Document(History::Restored);
        assert_eq!(view.catch_up(point(15, FORGOTTEN)), restored);
    }

    #[test]
    fn an_entry_that_was_cleaned_away_cannot_be_judged() {
        let not_known = CatchUp::Document(History::NotKnown);
        assert_eq!(view().catch_up(point(5, OURS)), not_known);
    }

    #[test]
    fn a_hole_after_a_known_entry_needs_the_document() {
        let view = LogView {
            entry: Some(OURS),
            rest_is_there: false,
            ..view()
        };
        let not_known = CatchUp::Document(History::NotKnown);
        assert_eq!(view.catch_up(point(5, OURS)), not_known);
    }

    #[test]
    fn a_page_that_started_over_shares_nothing_with_the_old_one() {
        let view = LogView {
            generation: Generation::new(4),
            entry: Some(OURS),
            ..view()
        };
        assert_eq!(view.catch_up(point(15, OURS)), CatchUp::OtherGeneration);
    }
}
