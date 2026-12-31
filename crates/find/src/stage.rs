//! The steps of a search. Each allows more than the one before, and runs only if it is needed.

use crate::constants::{ENOUGH, FULL, LEAST_ROUNDS};
use crate::terms::Terms;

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
    /// Words may be missing: any one of those that some page has is enough. All of them are still asked for, so the
    /// rarest decides which page comes first, and it can be said which ones a page lacks.
    SomeMissing,
}

/// Whether a page is sure to be what was asked for. The surer comes first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Certainty {
    /// It has every word as typed, or in a form that is certainly the same word, or a page above it has it. In a long text
    /// they are in one passage.
    Complete,
    /// Something is taken for what was typed, or missing, or the words are far apart.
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
            Self::Respelled => Some(Self::SomeMissing),
            Self::SomeMissing => None,
        }
    }

    /// So many times a search goes on with the next candidates before it stops with a full list. Of pages that lack a
    /// word the index knows best which come first: by what they lack.
    #[must_use]
    pub const fn least_rounds(self) -> usize {
        match self {
            Self::Title
            | Self::InTitle
            | Self::Typed
            | Self::InParts
            | Self::Inside
            | Self::Respelled => LEAST_ROUNDS,
            Self::SomeMissing => 1,
        }
    }

    /// Whether this step runs after `sure` pages were found that are sure, as far as a number can say.
    pub(crate) fn is_needed(self, terms: &Terms, sure: usize) -> bool {
        match self {
            Self::Title | Self::InTitle | Self::Typed | Self::Respelled => true,
            Self::InParts | Self::Inside => sure < ENOUGH,
            // A page without a common word can be a better answer than one that has all of them somewhere.
            Self::SomeMissing => sure <= FULL && terms.required().count() >= 2,
        }
    }
}
