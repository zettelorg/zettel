use zettel_text::title_words;

use crate::testing::{Words, show, typing};
use crate::title::{Title, match_title};

const SPELLINGS: [&str; 9] = [
    "Notes 14 March 2026",
    "Notes March 14, 2026",
    "Notes 14. März 2026",
    "14 mars 2026",
    "14 marzo 2026",
    "14 марта 2026",
    "Notes 2026-03-14",
    "Notes 14.03.2026",
    "Notes 14/3/2026",
];

fn words() -> Words {
    Words::new(100, &[("notes", 3)])
}

/// Percent of the weakest term that is required.
fn answered(typed: &str, title: &str) -> f64 {
    let terms = typing(typed, &words());
    let title = title_words(title);
    let texts: Vec<_> = title.words.iter().map(|word| word.text()).collect();
    let joined: Vec<_> = title
        .joined
        .iter()
        .map(|j| (j.text.as_str(), j.words.clone()))
        .collect();
    let title = Title {
        words: &texts,
        joined: &joined,
    };
    let shares = match_title(&terms, title).per_term.into_iter();
    let required = shares
        .zip(&terms.terms)
        .filter(|(_, term)| term.is_required());
    let least = required.map(|(share, _)| share.get()).fold(1.0, f64::min);
    (least * 100.0).round()
}

#[test]
fn every_spelling_of_a_date_finds_every_other() {
    for typed in [
        "14 march 2026 ",
        "March 14 2026 ",
        "14 мар 2026 ",
        "2026-03-14",
        "14th march 2026 ",
        "14th of march 2026 ",
        "14.03.2026",
        "14.3.2026",
        "14/03/2026",
    ] {
        for title in SPELLINGS {
            assert_eq!(answered(typed, title), 100.0, "{typed:?} in {title:?}");
        }
        assert_eq!(answered(typed, "Notes 15 March 2026"), 0.0, "{typed}");
    }
}

#[test]
fn a_date_without_its_year_counts_a_little_less() {
    for (typed, title, expected) in [
        ("14 march ", "Notes 14 March", 100.0),
        ("14 march ", "14. März 2026", 100.0),
        ("14 march ", "Notes 2026-03-14", 85.0),
        ("14 march 2026 ", "Party March 14", 85.0),
        ("2026-03-14 ", "14 March", 85.0),
        ("14 march ", "Party 14.03.2026", 85.0),
        ("14 march ", "Party 14.3.", 85.0),
        ("14.3.", "Party 14.3.", 100.0),
        ("14.3.", "14. März 2026", 100.0),
        ("14.03. ", "14 March", 100.0),
        ("14.3.", "Notes 14.03.2026", 85.0),
        ("14.3.", "Notes 2026-03-14", 85.0),
    ] {
        assert_eq!(answered(typed, title), expected, "{typed:?} in {title:?}");
    }
}

#[test]
fn other_words_and_numbers_are_no_dates() {
    for typed in [
        "32 march ",
        "14 marching ",
        "0 may ",
        "2026-13-14",
        "2026-3-32",
        "32.03.2026",
        "14.13.2026",
        "14.03.26",
        "014.03.2026",
        "\"14 march\"",
        "1.2.3 ",
        "14.3 ",
        "14/3",
        "14-3.",
        "14.13.",
        "\"14.3.\"",
    ] {
        let alternatives = show(&typing(typed, &words())).concat();
        assert!(
            alternatives
                .iter()
                .all(|spelling| !spelling.contains("mars") && !spelling.contains("2026.0")),
            "{typed}: {alternatives:?}"
        );
    }
}
