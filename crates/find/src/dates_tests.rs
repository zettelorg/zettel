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
    let dates = ["2026.03.14", "2022.05.11", "2023.11.05", "2026.04.03"];
    let dates = dates.map(|date| (date, 1));
    Words::new(100, &[&[("notes", 3)][..], &dates].concat())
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
        accented: &[],
    };
    let shares = match_title(&terms, title).per_term.into_iter();
    let required = shares
        .zip(&terms.terms)
        .filter(|(_, term)| term.is_required());
    let least = required
        .map(|(proof, _)| proof.map_or(0.0, |proof| proof.share().get()))
        .fold(1.0, f64::min);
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
        ("14 march ", "Notes 2026-03-14", 90.0),
        ("14 march 2026 ", "Party March 14", 90.0),
        ("2026-03-14 ", "14 March", 90.0),
        ("14 march ", "Party 14.03.2026", 90.0),
        ("14 march ", "Party 14.3.", 90.0),
        ("14.3.", "Party 14.3.", 100.0),
        ("14.3.", "14. März 2026", 100.0),
        ("14.03. ", "14 March", 100.0),
        ("14.3.", "Notes 14.03.2026", 90.0),
        ("14.3.", "Notes 2026-03-14", 90.0),
    ] {
        assert_eq!(answered(typed, title), expected, "{typed:?} in {title:?}");
    }
}

/// The month comes first in one spelling and last in the other.
#[test]
fn a_date_without_its_year_is_no_other_day() {
    for typed in ["5 november ", "november 5 ", "5.11.", "05.11. "] {
        for title in [
            "Notes 05.11.2023",
            "Notes 5.11.2023",
            "Notes 5.11.",
            "Notes 2023-11-05",
        ] {
            assert!(answered(typed, title) >= 90.0, "{typed:?} in {title:?}");
        }
        for title in [
            "Notes 2022-05-11",
            "Notes 11.05.2022",
            "Notes 11.5.",
            "Notes 11.5.2022",
        ] {
            assert_eq!(answered(typed, title), 0.0, "{typed:?} in {title:?}");
        }
    }
    for typed in ["11 may ", "11.5.", "11.05."] {
        assert!(answered(typed, "Notes 2022-05-11") >= 90.0, "{typed:?}");
        for title in ["Notes 05.11.2023", "Notes 5.11.2023", "Notes 2023-11-05"] {
            assert_eq!(answered(typed, title), 0.0, "{typed:?} in {title:?}");
        }
    }
    assert_eq!(answered("4 march ", "Notes 2026-04-03"), 0.0);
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
