//! The steps of a search. Each allows more than the one before, and runs only if it is needed.

use crate::constants::ENOUGH;
use crate::score::Whole;
use crate::terms::{Reading, Terms};

/// A step of a search. The pages of an earlier one stay, however well a later one finds them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stage {
    /// The text is all of a title.
    Title,
    /// The text is how a title begins, or a part of one. Only for a text of which the query language
    /// would leave something out.
    InTitle,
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
    pub(crate) const FIRST: Self = Self::Title;

    pub(crate) const fn next(self) -> Option<Self> {
        match self {
            Self::Title => Some(Self::InTitle),
            Self::InTitle => Some(Self::Typed),
            Self::Typed => Some(Self::InParts),
            Self::InParts => Some(Self::Respelled),
            Self::Respelled => Some(Self::OneDropped),
            Self::OneDropped => Some(Self::TwoDropped),
            Self::TwoDropped => None,
        }
    }

    /// The number of required terms that a page may lack.
    #[must_use]
    pub const fn missing(self) -> usize {
        match self {
            Self::Title | Self::InTitle | Self::Typed | Self::InParts | Self::Respelled => 0,
            Self::OneDropped => 1,
            Self::TwoDropped => 2,
        }
    }

    /// Whether a page that an earlier step found may get a better score here. Reading the text as a
    /// title and reading it as a query are equals, so the better of the two counts.
    pub(crate) const fn looks_again(self) -> bool {
        match self {
            Self::Title | Self::InTitle | Self::Typed => true,
            Self::InParts | Self::Respelled | Self::OneDropped | Self::TwoDropped => false,
        }
    }

    /// Whether this step runs after `found` pages were found by those before, as far as a number can
    /// say.
    pub(crate) fn is_needed(self, terms: &Terms, found: usize) -> bool {
        let required = terms.required().count();
        match self {
            Self::Title | Self::InTitle | Self::Typed | Self::Respelled => true,
            Self::InParts => found < ENOUGH,
            Self::OneDropped => found < ENOUGH && required >= 2,
            Self::TwoDropped => found < ENOUGH && required >= 4,
        }
    }

    /// How much of the query the pages of this step were found by.
    pub(crate) fn whole(self, terms: &Terms) -> Whole {
        let is_known = terms.required().all(|term| term.pages > 0);
        match (self, &terms.reading) {
            (Self::Title, _) => Whole::Title,
            (Self::InTitle, _) => Whole::AsTyped,
            (Self::Typed, Reading::AsTyped) if is_known => Whole::AsTyped,
            (Self::Typed, Reading::AsTyped | Reading::OtherLayout(_))
            | (Self::InParts | Self::Respelled, _) => Whole::Respelled,
            (Self::OneDropped | Self::TwoDropped, _) => Whole::WordMissing,
        }
    }
}
