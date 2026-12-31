//! What on a page stands for a typed word.
//!
//! This is the only place that says what is sure and what is a guess, and the order of the kinds is the only one there
//! is: whatever else is equal, a page with the better evidence comes first.

use zettel_text::WordEnd;

use crate::constants::{
    DOUBT, MOST_ALIKE, MOST_BEGINNING, MOST_BEGUN, MOST_FORM, MOST_INITIALS, MOST_INSIDE,
    MOST_RESPELLED, MOST_SIMILAR,
};
use crate::share::Share;

/// What was found, from the best to the least.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Evidence {
    /// The word itself, or another way to write the same: `Wi-Fi` for "wifi", `2026-03-14` for "14 march 2026".
    Whole,
    /// Another form of the word: `restoring` for "restore".
    Form,
    /// A longer word that begins with it, while it is still being typed: `Vacation` for "vacat".
    Begun,
    /// A word that begins alike and only ends otherwise. It is a form in some language, and nobody knows whether the page
    /// is in that one: `Rechnungen` for "Rechnung", but also `corner` for "corn".
    Alike,
    /// A longer word that begins with it, although nobody types it any more.
    Beginning,
    /// A word that is spelled almost like it.
    Respelled,
    /// A longer word that has it inside or at its end: `Mietvertrag` for "vertrag".
    Inside,
    /// Words that begin with its letters, or the reverse: `sla` and "Service level agreement".
    Initials,
    /// A word that begins like it and goes on otherwise: `Kündigung` for "kündigen", but also `Salad` for "salary". Better
    /// than nothing, and no more: see [`Self::is_there`].
    Similar,
}

/// Something that stands for a typed word, and how much of a full answer it is.
///
/// Only [`Proof::new`] makes one, so nothing is worth more than its kind can be.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Proof {
    evidence: Evidence,
    share: Share,
}

impl Evidence {
    /// The most that something of this kind is worth.
    #[must_use]
    pub const fn most(self) -> Share {
        match self {
            Self::Whole => Share::ALL,
            Self::Form => MOST_FORM,
            Self::Begun => MOST_BEGUN,
            Self::Alike => MOST_ALIKE,
            Self::Beginning => MOST_BEGINNING,
            Self::Respelled => MOST_RESPELLED,
            Self::Inside => MOST_INSIDE,
            Self::Initials => MOST_INITIALS,
            Self::Similar => MOST_SIMILAR,
        }
    }

    /// Whether the page certainly has what was typed. The beginning of a word is enough only for a word that is still
    /// being typed.
    #[must_use]
    pub const fn is_sure(self) -> bool {
        match self {
            Self::Whole | Self::Form | Self::Begun => true,
            Self::Alike
            | Self::Beginning
            | Self::Respelled
            | Self::Inside
            | Self::Initials
            | Self::Similar => false,
        }
    }

    /// Whether a page has the word at all, if this is all that it has of it. If not it lacks the word, and stands below
    /// every page that has it.
    #[must_use]
    pub const fn is_there(self) -> bool {
        match self {
            Self::Whole
            | Self::Form
            | Self::Begun
            | Self::Alike
            | Self::Beginning
            | Self::Respelled
            | Self::Inside
            | Self::Initials => true,
            Self::Similar => false,
        }
    }

    /// What a longer word is that begins with one that ends like this.
    #[must_use]
    pub(crate) const fn begins(end: WordEnd) -> Self {
        match end {
            WordEnd::Open => Self::Begun,
            WordEnd::Whole => Self::Beginning,
        }
    }
}

impl Proof {
    pub const FULL: Self = Self {
        evidence: Evidence::Whole,
        share: Share::ALL,
    };

    /// `part` of the most that this kind is worth.
    #[must_use]
    pub fn new(evidence: Evidence, part: Share) -> Self {
        Self {
            evidence,
            share: evidence.most().times(part),
        }
    }

    /// The same where the page only has it by so much, as in a text.
    #[must_use]
    pub fn weakened(self, by: Share) -> Self {
        Self {
            share: self.share.times(by),
            ..self
        }
    }

    /// Both together: worth as much as the better one, and as sure as the surer one.
    #[must_use]
    pub fn or(self, other: Self) -> Self {
        Self {
            evidence: self.evidence.min(other.evidence),
            share: self.share.max(other.share),
        }
    }

    /// How much it is to have it at all, whatever it is worth where it stands. The word itself, its forms and what is being
    /// typed are there. Of anything else nobody knows whether it is what was meant.
    #[must_use]
    pub fn presence(self) -> f64 {
        match self.evidence {
            Evidence::Whole | Evidence::Form | Evidence::Begun => 1.0,
            Evidence::Alike
            | Evidence::Beginning
            | Evidence::Respelled
            | Evidence::Inside
            | Evidence::Initials
            | Evidence::Similar => 1.0 - DOUBT * (1.0 - self.evidence.most().get()),
        }
    }

    #[must_use]
    pub const fn evidence(self) -> Evidence {
        self.evidence
    }

    #[must_use]
    pub const fn share(self) -> Share {
        self.share
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const KINDS: [Evidence; 9] = [
        Evidence::Whole,
        Evidence::Form,
        Evidence::Begun,
        Evidence::Alike,
        Evidence::Beginning,
        Evidence::Respelled,
        Evidence::Inside,
        Evidence::Initials,
        Evidence::Similar,
    ];

    #[test]
    fn a_better_kind_can_be_worth_more_than_any_lesser_one() {
        assert!(KINDS.is_sorted_by(|better, lesser| better < lesser));
        assert!(KINDS.is_sorted_by(|better, lesser| better.most() > lesser.most()));
    }

    #[test]
    fn only_the_word_its_forms_and_what_is_being_typed_are_sure() {
        let sure: Vec<_> = KINDS.into_iter().filter(|kind| kind.is_sure()).collect();
        assert_eq!(sure, [Evidence::Whole, Evidence::Form, Evidence::Begun]);
    }

    /// Whatever is worth more, nothing that is sure stands behind something that is not.
    #[test]
    fn every_kind_that_is_sure_is_better_than_every_guess() {
        assert!(KINDS.is_sorted_by_key(|kind| !kind.is_sure()));
    }

    proptest! {
        #[test]
        fn two_proofs_are_no_less_than_each(
            one in (0_usize..9, 0.0..1.0_f64),
            other in (0_usize..9, 0.0..1.0_f64),
        ) {
            let proof = |(kind, part): (usize, f64)| Proof::new(KINDS[kind], Share::new(part));
            let [one, other] = [one, other].map(proof);
            let both = one.or(other);
            prop_assert_eq!(both, other.or(one));
            for each in [one, other] {
                prop_assert!(both.share() >= each.share() && both.evidence() <= each.evidence());
                prop_assert!(each.share() <= each.evidence().most());
            }
        }
    }
}
