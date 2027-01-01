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
    // A piece of a word is a guess, however sure it is that it is there.
    assert_eq!(guesses(&index, "arden"), [(0, true), (1, true)]);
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
fn pages_that_lack_a_word_come_below_one_that_has_all() {
    let titles = [
        "Half marathon training",
        "Half term",
        "Marathon",
        "Training plan",
    ];
    let all = guesses(&index(&titles), "half marathon training ");
    assert_eq!((all[0], all.len()), ((0, false), 4));
    assert!(all[1..].iter().all(|(_, is_guess)| *is_guess));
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

/// "resume" and "résumé" are two words. Whoever types one of them is given the other one as well, and below.
#[test]
fn a_title_with_the_accents_that_were_typed_comes_first() {
    let index = index(&["Résumé", "Resume a broken upload", "Résumé of Lena", "Menu"]);
    assert_eq!(found(&index, "resume")[..2], [1, 0]);
    assert_eq!(found(&index, "résumé"), [0, 2, 1]);
    // Where nothing has the word otherwise, nobody has to know how it is written.
    assert_eq!(found(&index, "RESUME OF LENA")[0], 2);
}

/// `ß` and `ø` are letters of their own, and an accent is the same one whether it is written as one with its letter or not.
#[test]
fn a_letter_of_its_own_is_no_accent() {
    let index = index(&[
        "Straße 9 Strasse",
        "Straße",
        "Re\u{301}sume\u{301}",
        "Smørrebrød",
        "Smorrebrod 2",
    ]);
    let whole = |text: &str| {
        let hits = index.search(text);
        let first = hits.first().unwrap();
        (first.number, first.whole)
    };
    assert_eq!(whole("strasse"), (1, Whole::Title));
    assert_eq!(whole("straße"), (1, Whole::Title));
    assert_eq!(whole("résumé"), (2, Whole::Title));
    assert_eq!(whole("re\u{301}sume\u{301}"), (2, Whole::Title));
    assert_eq!(whole("smorrebrod"), (3, Whole::Title));
}

/// A word that only begins like the typed one is found, and stands below whatever has the word.
#[test]
fn salad_is_no_salary() {
    let index = index(&[
        "Potato salad review",
        "Letter about the salary, and a review",
        "Kündigung",
        "Wie wir kündigen",
    ]);
    assert_eq!(found(&index, "salary review "), [1, 0]);
    let hits = index.search("kündigen ");
    let hits: Vec<_> = hits.iter().map(|hit| (hit.number, hit.whole)).collect();
    // A word like it is nothing of the word, and better than nothing.
    assert_eq!(hits, [(3, Whole::AsTyped), (2, Whole::WordMissing)]);
}
