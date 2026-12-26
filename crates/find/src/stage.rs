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
    /// A word may be the end of a longer one, in texts too.
    Inside,
    /// Also in other spellings.
    Respelled,
    /// One word may be missing.
    OneDropped,
    /// Two may.
    TwoDropped,
    /// Any one of the words that some page has is enough, if no page has every word. All of them are still asked for, so the rarest
    /// decides which page comes first, and it can be said which ones a page lacks.
    Rarest,
}

/// Whether a page has all that was typed. The surer comes first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Certainty {
    /// It has every word as typed, or in a form that is certainly the same word.
    Complete,
    /// Something is taken for what was typed, or missing.
    Guessed,
}

impl Stage {
    pub(crate) const FIRST: Self = Self::Title;

    pub(crate) const fn next(self) -> Option<Self> {
        match self {
            Self::Title => Some(Self::InTitle),
            Self::InTitle => Some(Self::Typed),
            Self::Typed => Some(Self::InParts),
            Self::InParts => Some(Self::Inside),
            Self::Inside => Some(Self::Respelled),
            Self::Respelled => Some(Self::OneDropped),
            Self::OneDropped => Some(Self::TwoDropped),
            Self::TwoDropped => Some(Self::Rarest),
            Self::Rarest => None,
        }
    }

    /// The number of required terms that a page may lack.
    #[must_use]
    pub const fn missing(self) -> usize {
        match self {
            Self::Title
            | Self::InTitle
            | Self::Typed
            | Self::InParts
            | Self::Inside
            | Self::Respelled => 0,
            Self::OneDropped => 1,
            Self::TwoDropped => 2,
            // All but one, however many there are. One is always asked for, see `Step::least`.
            Self::Rarest => usize::MAX,
        }
    }

    /// Whether a page that an earlier step found may get a better score here. Reading the text as a
    /// title and reading it as a query are equals, so the better of the two counts.
    pub(crate) const fn looks_again(self) -> bool {
        match self {
            Self::Title | Self::InTitle | Self::Typed => true,
            Self::InParts
            | Self::Inside
            | Self::Respelled
            | Self::OneDropped
            | Self::TwoDropped
            | Self::Rarest => false,
        }
    }

    /// Whether this step runs after `found` pages were found by those before, as far as a number can
    /// say.
    pub(crate) fn is_needed(self, terms: &Terms, found: usize) -> bool {
        let required = terms.required().count();
        match self {
            Self::Title | Self::InTitle | Self::Typed | Self::Respelled => true,
            Self::InParts | Self::Inside => found < ENOUGH,
            Self::OneDropped => found < ENOUGH && required >= 2,
            Self::TwoDropped => found < ENOUGH && required >= 4,
            Self::Rarest => found < ENOUGH && required >= 2,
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
            | (Self::InParts | Self::Inside | Self::Respelled, _) => Whole::Respelled,
            (Self::OneDropped | Self::TwoDropped | Self::Rarest, _) => Whole::WordMissing,
        }
    }

    /// How sure it is that the pages of this step are what was asked for.
    pub(crate) const fn certainty(self, reading: &Reading) -> Certainty {
        match (self, reading) {
            (Self::Title | Self::InTitle, _)
            | (Self::Typed | Self::InParts | Self::Inside, Reading::AsTyped) => Certainty::Complete,
            (Self::Typed | Self::InParts | Self::Inside, Reading::OtherLayout(_))
            | (Self::Respelled | Self::OneDropped | Self::TwoDropped | Self::Rarest, _) => {
                Certainty::Guessed
            }
        }
    }
}
