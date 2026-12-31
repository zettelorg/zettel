//! Longer words that end with a typed one: "wasserhahn" is also in `hauptwasserhahn`.
//!
//! Titles are few, so a word is looked for anywhere inside their words from the start. Texts are looked through
//! only when little else was found, and only for the end of a word. That is where German has the word that
//! says what something is.

use std::cmp::Reverse;

use zettel_text::{Pattern, WordEnd};

use crate::best::best;
use crate::constants::{COMPOUNDS, INSIDE_WORD, PER_ERROR, SPELLINGS, TWO_ERRORS};
use crate::evidence::{Evidence, Proof};
use crate::quality::{Likeness, is_number, quality};
use crate::share::Share;
use crate::terms::{Alternative, Term, Terms};
use crate::understand::weigh;
use crate::vocabulary::{Errors, Vocabulary};

/// Lets each required word also mean the longer ones that end with it. Says whether there are any.
pub(crate) fn add(terms: &mut Terms, words: &dyn Vocabulary) -> bool {
    let mut is_changed = false;
    for term in terms.terms.iter_mut().filter(|term| term.is_required()) {
        let Some(typed) = part(term, INSIDE_WORD) else {
            continue;
        };
        let longer = words.ending_with(&typed.text);
        let longer = best(longer, COMPOUNDS, |(word, pages)| {
            (Reverse(*pages), word.clone())
        });
        let before = term.alternatives.len();
        for (word, _) in longer {
            if let Some(proof) = quality(&typed.text, &word, typed.end, Likeness::Certain) {
                term.offer(Alternative::word(word, WordEnd::Whole, proof));
            }
        }
        if term.alternatives.len() > before {
            weigh(term, words);
            is_changed = true;
        }
    }
    is_changed
}

/// Longer words that end with a misspelled one: "kreisäge" is `tischkreissäge`.
pub(crate) fn respelled(typed: &Pattern, words: &dyn Vocabulary) -> Vec<Alternative> {
    if typed.text.chars().nth(TWO_ERRORS - 1).is_none() {
        return Vec::new();
    }
    let longer = words.ending_like(&typed.text, Errors::One);
    let longer = best(longer, SPELLINGS, |longer| {
        (Reverse(longer.pages), longer.word.clone())
    });
    let proof = |errors: Errors| {
        let right = Share::new(1.0 - PER_ERROR * f64::from(errors.count()));
        Proof::new(Evidence::Inside, right)
    };
    longer
        .map(|longer| Alternative::word(longer.word, WordEnd::Whole, proof(longer.errors)))
        .collect()
}

/// The typed word, if it has so many letters and nothing else.
fn part(term: &Term, letters: usize) -> Option<Pattern> {
    let typed = term.typed.as_ref()?;
    let is_long = typed.text.chars().nth(letters - 1).is_some();
    (is_long && !is_number(&typed.text)).then(|| typed.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Words, show, typing};

    #[test]
    fn a_word_also_means_longer_ones_that_end_with_it() {
        let words = Words::new(
            1_000,
            &[
                ("hauptwasserhahn", 1),
                ("gartenwasserhahn", 2),
                ("wasser", 9),
                ("hahn", 3),
            ],
        );
        let mut terms = typing("wasserhahn ", &words);
        assert!(add(&mut terms, &words));
        let shown = show(&terms).concat();
        for longer in ["hauptwasserhahn", "gartenwasserhahn"] {
            assert!(shown.iter().any(|word| word.contains(longer)), "{shown:?}");
        }
        assert_eq!(terms.terms[0].pages, 2);
        // Too many words end with the same four letters, and a longer number is another number.
        for typed in ["hahn ", "12345 "] {
            assert!(!add(&mut typing(typed, &words), &words), "{typed}");
        }
    }

    #[test]
    fn a_misspelled_word_can_be_the_end_of_a_longer_one() {
        let words = Words::new(1_000, &[("tischkreissage", 1), ("kreislauf", 1)]);
        let found = |typed: &str| {
            let pattern = Pattern {
                text: typed.to_owned(),
                end: WordEnd::Whole,
            };
            respelled(&pattern, &words).len()
        };
        assert_eq!(found("kreisage"), 1);
        assert_eq!(found("kreislage"), 1);
        // Too many errors, or too short to tell.
        assert_eq!([found("kraislage"), found("reisage")], [0, 0]);
    }
}
