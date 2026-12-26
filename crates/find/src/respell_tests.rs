use proptest::prelude::*;

use super::*;
use crate::testing::{Words, show, typing};

fn words() -> Words {
    Words::new(
        10_000,
        &[
            ("espresso", 3),
            ("express", 4),
            ("insurance", 40),
            ("insured", 5),
            ("lasagne", 2),
            ("passwords", 9),
            ("holz", 4),
            ("haus", 12),
            ("häuser", 1),
            ("hauser", 7),
            ("receive", 60),
            ("recieve", 2),
            ("report", 70),
            ("rapport", 1),
            ("budget", 20),
            ("budgets", 6),
            ("20", 3),
            ("26", 4),
        ],
    )
}

/// The other spellings of the first word, or nothing if there are none.
fn respelled(text: &str) -> Vec<String> {
    let terms = typing(text, &words());
    let before = show(&terms).remove(0);
    match respell(terms, &words()) {
        Respelled::Unchanged(_) => Vec::new(),
        Respelled::Changed(terms) => {
            let mut after = show(&terms).remove(0);
            assert_eq!(after[..before.len()], before, "what was there stays");
            after.split_off(before.len())
        }
    }
}

#[test]
fn a_word_that_occurs_stays() {
    // On few pages, but nothing better is near.
    assert_eq!(respelled("espresso machine"), [""; 0]);
    assert_eq!(respelled("report "), [""; 0]);
    // A much more common neighbour casts doubt on it.
    assert_eq!(respelled("recieve "), ["receive 85", "~receiv 77"]);
}

#[test]
fn an_unknown_word_with_a_known_stem_gets_the_spelling_of_that_stem() {
    assert_eq!(respelled("insurence "), ["insurance 85", "~insur 77"]);
}

#[test]
fn two_errors_are_tried_when_one_finds_nothing() {
    assert_eq!(respelled("lasanga "), ["lasagne 70", "~lasagn 63"]);
    assert_eq!(respelled("lsnga "), [""; 0]);
}

#[test]
fn an_unfinished_word_is_no_error() {
    assert_eq!(respelled("passw res"), ["passw* 75"]);
    assert_eq!(respelled("budge plan"), ["budge* 75"]);
}

#[test]
fn a_known_beginning_is_respelled_only_if_it_is_rare() {
    // As it is typed, "passw" begins a word, so there is nothing to doubt.
    assert_eq!(respelled("passw"), [""; 0]);
    assert_eq!(respelled("pasw"), ["passwords 75", "~password 68"]);
}

#[test]
fn one_word_can_be_two() {
    assert_eq!(respelled("holzhaus "), ["holz*&haus* 60"]);
    assert_eq!(respelled("holzhäuser ")[0], "holz*&hauser* 60");
    assert_eq!(respelled("holzofen "), [""; 0]);
}

#[test]
fn digits_are_split_side_by_side_and_never_respelled() {
    assert_eq!(respelled("2027 "), [""; 0]);
    assert_eq!(respelled("202620 "), [""; 0]);
    let words = Words::new(100, &[("202", 1), ("620", 1)]);
    let Respelled::Changed(terms) = respell(typing("202620 ", &words), &words) else {
        panic!("two numbers");
    };
    assert_eq!(
        show(&terms)[0].last().map(String::as_str),
        Some("202+620 95")
    );
}

#[test]
fn whole_words_come_before_beginnings() {
    let words = Words::new(1_000, &[("contact", 3), ("contracts", 3)]);
    let Respelled::Changed(terms) = respell(typing("contrct", &words), &words) else {
        panic!("a misspelling");
    };
    let spellings = show(&terms).remove(0);
    let place = |spelling| spellings.iter().position(|found| found == spelling);
    assert!(place("contact 85").is_some_and(|whole| Some(whole) < place("contracts 75")));
}

#[test]
fn at_most_six_spellings_are_tried() {
    let near = [
        "bord", "cord", "ford", "lord", "nord", "sord", "word", "tord",
    ];
    let words = Words::new(1_000, &near.map(|word| (word, 7)));
    let Respelled::Changed(terms) = respell(typing("zord ", &words), &words) else {
        panic!("a misspelling");
    };
    let spellings = show(&terms)[0]
        .iter()
        .filter(|s| s.ends_with("ord 75"))
        .count();
    assert_eq!(spellings, SPELLINGS);
}

#[test]
fn a_respelled_word_always_weighs_something() {
    let words = Words::new(1, &[("there", 1)]);
    let Respelled::Changed(terms) = respell(typing("thare ", &words), &words) else {
        panic!("a misspelling");
    };
    assert!(terms.terms[0].rarity.get() >= LEAST_RARITY);
    let words = Words::new(100_000, &[("there", 100_000)]);
    let Respelled::Changed(terms) = respell(typing("thare ", &words), &words) else {
        panic!("a misspelling");
    };
    assert_eq!(terms.terms[0].rarity.get(), LEAST_RARITY);
}

#[test]
fn very_long_words_are_not_respelled() {
    const WORD: &str = "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx";
    assert_eq!(WORD.len(), LONGEST_RESPELLED);
    let words = Words::new(10_000, &[(WORD, 900)]);
    for (typed, is_changed) in [
        (WORD.replacen('x', "y", 1), true),
        (WORD.replacen('x', "yx", 1), false),
    ] {
        let respelled = respell(typing(&format!("{typed} "), &words), &words);
        assert_eq!(matches!(respelled, Respelled::Changed(_)), is_changed);
    }
}

#[test]
fn optional_words_are_not_respelled() {
    let words = Words::new(10_000, &[("form", 900), ("dad", 50)]);
    let terms = typing("from dad ", &words);
    assert!(matches!(respell(terms, &words), Respelled::Unchanged(_)));
}

fn similar(errors: Errors) -> Similar {
    Similar {
        word: "word".to_owned(),
        errors,
        pages: 9,
    }
}

proptest! {
    #[test]
    fn one_more_error_never_raises_the_credit(is_beginning: bool, has_other_first_letter: bool) {
        let guess = |errors| Guess { found: similar(errors), is_beginning, has_other_first_letter };
        let [one, two] = [Errors::One, Errors::Two].map(guess);
        prop_assert!(two.credit() < one.credit() && one.credit() < Share::ALL);
        prop_assert!(two.cost() > one.cost());
    }
}
