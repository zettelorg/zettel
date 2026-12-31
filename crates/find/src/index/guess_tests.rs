//! What is a guess, and when there is one.

use super::TitleIndex;
use super::tests::{found, row};
use crate::score::{Days, Visits, Whole};
use crate::stage::Certainty;

fn index(titles: &[&str]) -> TitleIndex {
    let mut index = TitleIndex::default();
    index.replace((0..).zip(titles).map(|(number, title)| row(number, title)));
    index
}

fn guesses(index: &TitleIndex, text: &str) -> Vec<(u32, bool)> {
    let hits = index.search(text).into_iter();
    hits.map(|hit| (hit.number, hit.certainty == Certainty::Guessed))
        .collect()
}

#[test]
fn a_title_with_every_word_comes_before_any_guess() {
    let mut index = index(&[
        "Fahrrad",
        "What the crew of the old white ferry says about hauling the Fährenseil in winter",
    ]);
    // By its score alone, the page that somebody has open all day would win.
    let often = Visits::new(99.0, Days::new(0.0));
    index.personal([(0, often)], [0]);
    assert_eq!(guesses(&index, "fähre"), [(1, false), (0, true)]);
}

#[test]
fn a_guess_says_that_it_is_one() {
    let index = index(&["Garden plan", "Garden party", "Дорожная карта"]);
    assert_eq!(guesses(&index, "garden plan "), [(0, false), (1, true)]);
    assert_eq!(guesses(&index, "gardne plan "), [(0, true), (1, true)]);
    assert_eq!(guesses(&index, "arden"), [(0, false), (1, false)]);
    // Another keyboard layout is a guess too.
    assert_eq!(guesses(&index, "rfhnf"), [(2, true)]);
}

/// A guess can be one for all that was typed.
#[test]
fn a_guess_says_whether_a_word_is_missing() {
    let index = index(&["Recipes", "Family recipes", "Garden"]);
    let wholes = |text: &str| -> Vec<_> {
        let hits = index.search(text).into_iter();
        hits.map(|hit| (hit.number, hit.whole)).collect()
    };
    assert_eq!(wholes("recipes"), [(0, Whole::Title), (1, Whole::AsTyped)]);
    let respelled = [(0, Whole::Respelled), (1, Whole::Respelled)];
    assert_eq!(wholes("recipies"), respelled);
    let missing = [(0, Whole::WordMissing), (1, Whole::WordMissing)];
    assert_eq!(wholes("soup recipes"), missing);
}

#[test]
fn any_word_is_enough_if_nothing_else_is_found_and_the_rarest_counts_most() {
    let index = index(&[
        "First aid",
        "Q1 goals",
        "First steps",
        "First of May",
        "Hats",
    ]);
    let found_by = guesses(&index, "goals first quarter ");
    assert_eq!(found_by.first(), Some(&(1, true)));
    assert_eq!(found_by.len(), 4, "the others have a word too");
    // Two of three words are better.
    assert_eq!(found(&index, "goals q1 quarter "), [1]);
    assert!(found(&index, "nothing of that ").is_empty());
}

#[test]
fn one_word_is_not_enough_behind_a_page_with_every_word() {
    let mut titles = vec![
        "Half marathon training",
        "Half term",
        "Marathon",
        "Training plan",
    ];
    let text = "half marathon training ";
    assert_eq!(found(&index(&titles), text), [0]);
    // A page that lacks one keeps nobody from looking further.
    titles[0] = "Half marathon";
    let all = found(&index(&titles), text);
    assert_eq!((all.first(), all.len()), (Some(&0), 4));
}

#[test]
fn people_ask_in_german_and_in_english() {
    let index = index(&["Kaution", "How we work", "Wie wir arbeiten", "Der Garten"]);
    assert_eq!(guesses(&index, "wie ist die kaution "), [(0, false)]);
    assert_eq!(guesses(&index, "what is the kaution "), [(0, false)]);
    // Alone they are words like any other.
    assert_eq!(found(&index, "wie "), [2]);
    // And next to others they still help.
    assert_eq!(found(&index, "der garten ")[0], 3);
}
