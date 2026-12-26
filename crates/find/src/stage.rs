//! The steps of a search. Each allows more than the one before, and runs only if it is needed.

use crate::constants::ENOUGH;
use crate::score::Whole;
use crate::terms::{Reading, Terms};

/// A step of a search. The pages of an earlier one stay, however well a later one finds them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stage {
    /// Every word as typed, in any form.
    Typed,
    /// The parts of a compound need not be side by side.
    InParts,
    /// Also in other spellings.
    Respelled,
    /// One word may be missing.
    OneDropped,
    /// Two may.
    TwoDropped,
}

impl Stage {
    /// The number of required terms that a page may lack.
    #[must_use]
    pub const fn missing(self) -> usize {
        match self {
            Self::Typed | Self::InParts | Self::Respelled => 0,
            Self::OneDropped => 1,
            Self::TwoDropped => 2,
        }
    }

    /// Whether this step runs after `found` pages were found by those before. For
    /// [`Self::Respelled`] that is not for a number to say.
    #[must_use]
    pub fn is_needed(self, terms: &Terms, found: usize) -> bool {
        let required = terms.required().count();
        match self {
            Self::Typed | Self::Respelled => true,
            Self::InParts => found < ENOUGH,
            Self::OneDropped => found < ENOUGH && required >= 2,
            Self::TwoDropped => found < ENOUGH && required >= 4,
        }
    }

    /// How much of the query the pages of this step were found by.
    #[must_use]
    pub fn whole(self, terms: &Terms) -> Whole {
        let is_known = terms.required().all(|term| term.pages > 0);
        match (self, &terms.reading) {
            (Self::Typed, Reading::AsTyped) if is_known => Whole::AsTyped,
            (Self::Typed, Reading::AsTyped | Reading::OtherLayout(_))
            | (Self::InParts | Self::Respelled, _) => Whole::Respelled,
            (Self::OneDropped | Self::TwoDropped, _) => Whole::WordMissing,
        }
    }
}
