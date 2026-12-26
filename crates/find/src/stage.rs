//! The steps of a search. Each allows more than the one before, and runs only if it is needed.

use crate::constants::ENOUGH;
use crate::score::Whole;
use crate::terms::{Reading, Terms};

/// A step of a search. The pages of an earlier one stay, however well a later one finds them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stage {
    /// Every word as typed, in any form.
    Typed,
    /// Also in other spellings.
    Respelled,
    /// One word may be missing.
    OneDropped,
    /// Two may.
    TwoDropped,
}

impl Stage {
    /// The number of terms that a page may lack.
    #[must_use]
    pub const fn missing(self) -> usize {
        match self {
            Self::Typed | Self::Respelled => 0,
            Self::OneDropped => 1,
            Self::TwoDropped => 2,
        }
    }

    /// The first step that leaves words out, if there are words to leave out and `typed`, the
    /// number of pages found as typed, is not enough.
    #[must_use]
    pub const fn drops_one(terms: &Terms, typed: usize) -> bool {
        terms.terms.len() >= 2 && typed < ENOUGH
    }

    /// The second, if `all`, the pages found by all steps before, are not enough.
    #[must_use]
    pub const fn drops_two(terms: &Terms, all: usize) -> bool {
        terms.terms.len() >= 4 && all < ENOUGH
    }

    /// How much of the query the pages of this step were found by.
    #[must_use]
    pub fn whole(self, terms: &Terms) -> Whole {
        let is_known = terms.terms.iter().all(|term| term.pages > 0);
        match (self, &terms.reading) {
            (Self::Typed, Reading::AsTyped) if is_known => Whole::AsTyped,
            (Self::Typed, Reading::AsTyped | Reading::OtherLayout(_)) | (Self::Respelled, _) => {
                Whole::Respelled
            }
            (Self::OneDropped | Self::TwoDropped, _) => Whole::WordMissing,
        }
    }
}
