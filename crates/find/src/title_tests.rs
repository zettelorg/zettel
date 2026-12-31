use zettel_text::{Need, TitleWord, title_words};

use super::*;
use crate::constants::{JOINED, SPLIT};
use crate::evidence::Evidence;
use crate::terms::{Rarity, Reading};

fn with_title<T>(title: &str, look: impl FnOnce(Title<'_>) -> T) -> T {
    let words = title_words(title);
    let texts: Vec<_> = words.words.iter().map(TitleWord::text).collect();
    let joined: Vec<_> = words
        .joined
        .iter()
        .map(|joined| (joined.text.as_str(), joined.words.clone()))
        .collect();
    look(Title {
        words: &texts,
        joined: &joined,
        accented: &[],
    })
}

fn term(typed: Option<(&str, WordEnd)>, alternatives: Vec<Alternative>) -> Term {
    Term {
        typed: typed.map(|(text, end)| Pattern {
            text: text.to_owned(),
            end,
        }),
        alternatives,
        need: Need::Required,
        pages: 1,
        rarity: Rarity::new(1, 10),
    }
}

fn whole(text: &str) -> Term {
    let typed = Alternative::word(text, WordEnd::Whole, Proof::FULL);
    term(Some((text, WordEnd::Whole)), vec![typed])
}

fn terms(terms: Vec<Term>) -> Terms {
    Terms {
        terms,
        excluded: Vec::new(),
        reading: Reading::AsTyped,
        likeness: Likeness::Guessed,
    }
}

/// Percent for each term, then coverage and order.
fn matched(title: &str, wanted: Vec<Term>) -> (Vec<f64>, f64, f64) {
    let found = with_title(title, |title| match_title(&terms(wanted), title));
    let percent = |share: Share| (share.get() * 100.0).round();
    let worth = |proof: Option<Proof>| percent(proof.map_or(Share::NONE, Proof::share));
    (
        found.per_term.into_iter().map(worth).collect(),
        percent(found.coverage),
        percent(found.order),
    )
}

#[test]
fn coverage_and_order_say_how_the_title_is_used() {
    let words = |words: &[&str]| words.iter().map(|word| whole(word)).collect();
    for (title, wanted, expected) in [
        (
            "Release checklist",
            &["release", "checklist"][..],
            (vec![100.0, 100.0], 100.0, 100.0),
        ),
        (
            "Checklist for a release",
            &["release", "checklist"],
            (vec![100.0, 100.0], 50.0, 0.0),
        ),
        (
            "Release the checklist",
            &["release", "checklist"],
            (vec![100.0, 100.0], 67.0, 100.0),
        ),
        (
            "Release new checklist",
            &["release", "checklist"],
            (vec![100.0, 100.0], 67.0, 50.0),
        ),
        ("Release notes", &["release"], (vec![100.0], 50.0, 50.0)),
        ("Old release", &["release"], (vec![100.0], 50.0, 0.0)),
        (
            "Release notes",
            &["release", "checklist"],
            (vec![100.0, 0.0], 50.0, 50.0),
        ),
        ("", &["release"], (vec![0.0], 0.0, 0.0)),
        ("会議 メモ", &["会議"], (vec![100.0], 25.0, 50.0)),
        ("🎄 Release 🎉", &["release"], (vec![100.0], 100.0, 50.0)),
        ("🎄 Release", &["🎄"], (vec![100.0], 50.0, 50.0)),
        ("Дорожная карта", &["карта"], (vec![100.0], 50.0, 0.0)),
    ] {
        assert_eq!(
            matched(title, words(wanted)),
            expected,
            "{title} {wanted:?}"
        );
    }
}

#[test]
fn a_compound_is_found_as_one_word() {
    let (per_term, coverage, _) = matched("Wi-Fi setup", vec![whole("wifi")]);
    assert_eq!((per_term, coverage), (vec![100.0], 67.0));
    let start = Alternative::word(
        "192.168.1.2",
        WordEnd::Open,
        Proof::new(Evidence::Whole, JOINED),
    );
    assert_eq!(
        matched("Host 192.168.1.20", vec![term(None, vec![start])]).0,
        [95.0]
    );
}

#[test]
fn the_best_alternative_counts() {
    let espresso = || {
        vec![
            Alternative::word("expresso", WordEnd::Whole, Proof::FULL),
            Alternative::word(
                "espresso",
                WordEnd::Whole,
                Proof::new(Evidence::Form, Share::ALL),
            ),
        ]
    };
    let typed = Some(("expresso", WordEnd::Whole));
    assert_eq!(matched("Espresso", vec![term(typed, espresso())]).0, [85.0]);
    assert_eq!(
        matched("Expresso, not espresso", vec![term(typed, espresso())]).0,
        [100.0]
    );
}

#[test]
fn a_phrase_needs_its_words_side_by_side() {
    let phrase = || {
        vec![term(
            None,
            vec![Alternative::phrase(&["save", "ack"], Proof::FULL)],
        )]
    };
    assert_eq!(
        matched("On save ack now", phrase()),
        (vec![100.0], 50.0, 100.0)
    );
    assert_eq!(matched("Save the ack", phrase()).0, [0.0]);
}

#[test]
fn the_parts_of_a_split_word_can_be_anywhere() {
    let parts = ["holz", "haus"].map(|text| Pattern {
        text: text.to_owned(),
        end: WordEnd::Open,
    });
    let split = Alternative {
        form: Form::All(parts.to_vec()),
        proof: Proof::new(Evidence::Respelled, SPLIT),
    };
    let wanted = || vec![term(None, vec![split.clone()])];
    assert_eq!(matched("Haus aus Holz", wanted()), (vec![30.0], 67.0, 50.0));
    assert_eq!(matched("Haus", wanted()).0, [0.0]);
}

#[test]
fn a_phrase_is_looked_for_as_a_sequence() {
    let form = Alternative::phrase(&["espresso", "machine"], Proof::FULL).form;
    assert!(with_title("The espresso machine", |title| has_form(
        &form, title
    )));
    assert!(!with_title("Machine for espresso", |title| has_form(
        &form, title
    )));
}

#[test]
fn common_words_between_the_answers_are_no_gap() {
    let query = terms(vec![whole("watering"), whole("plants")]);
    let of = |title| with_title(title, |title| match_title(&query, title).order);
    assert_eq!(of("Who waters the plants"), Share::ALL);
    assert_eq!(of("Water new plants"), ORDER_WITH_GAPS);
    assert_eq!(of("Plants and the water"), Share::NONE);
}
