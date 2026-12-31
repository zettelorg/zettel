use proptest::prelude::*;

use super::*;
use crate::testing::{Words, show, typing};

fn words() -> Words {
    Words::new(
        1_000,
        &[
            ("wifi", 3),
            ("router", 40),
            ("18000", 1),
            ("2026", 30),
            ("roadmap", 8),
            ("карта", 5),
            ("restore", 9),
        ],
    )
}

fn alternatives(text: &str) -> Vec<Vec<String>> {
    show(&typing(text, &words()))
}

#[test]
fn a_word_also_means_its_other_forms() {
    assert_eq!(
        alternatives("restoring backu"),
        [
            vec!["restoring", "~restor 85", "^restor 80", "^restoring 80"],
            vec!["backu", "backu* 70", "~backu 85", "^backu 80"]
        ]
    );
}

#[test]
fn quotes_mean_what_was_typed() {
    assert_eq!(alternatives("\"wi fi\""), [["wi+fi"]]);
    assert_eq!(
        alternatives("\"restoring\" \"18000\""),
        [["restoring"], ["18000"]]
    );
    let terms = typing("\"restoring\"", &words());
    assert_eq!(terms.terms[0].typed, None);
}

#[test]
fn neighbours_are_joined_if_that_is_a_word() {
    assert_eq!(
        alternatives("wi fi router "),
        [
            vec!["wi", "wifi 95"],
            vec!["fi", "wifi 95"],
            vec!["router", "~router 85", "^router 80", "^rout 80"]
        ]
    );
    // The second word may go on.
    assert_eq!(
        alternatives("wi f"),
        [
            vec!["wi", "wif 95", "wif* 66"],
            vec!["f", "f* 70", "wif 95", "wif* 66"]
        ]
    );
    assert_eq!(
        alternatives("rou te")[1],
        ["te", "te* 70", "route 95", "route* 66"]
    );
    assert_eq!(alternatives("router restore ").concat().len(), 7);
}

#[test]
fn compounds_are_one_word_or_a_sequence() {
    assert_eq!(alternatives("wi-fi "), [["wi+fi", "wifi"]]);
}

#[test]
fn numbers_are_found_with_and_without_separators() {
    assert_eq!(alternatives("18000 "), [["18000", "18+000 95"]]);
    assert_eq!(alternatives("1234567 "), [["1234567", "1+234+567 95"]]);
    assert_eq!(alternatives("18,000 "), [["18+000", "18000 95"]]);
    assert_eq!(
        alternatives("18 000 "),
        [["18", "18000 95"], ["000", "18000 95"]]
    );
    assert_eq!(alternatives("404 "), [["404"]]);
    assert_eq!(alternatives("10,0,1 "), [["10+0+1"]]);
}

#[test]
fn joined_digits_are_a_whole_number() {
    // 18 and 000 are 18000, and not the beginning of 180001.
    let words = Words::new(1_000, &[("180001", 1)]);
    let shown = show(&typing("18 000", &words)).concat();
    assert!(
        shown.iter().all(|spelling| !spelling.starts_with("18000")),
        "{shown:?}"
    );
}

#[test]
fn versions_are_found_with_and_without_their_v() {
    assert_eq!(alternatives("v2.4.1 "), [["v2+4+1", "v2.4.1", "2+4+1 95"]]);
    assert_eq!(alternatives("2.4.1 "), [["2+4+1", "2.4.1", "v2.4.1 95"]]);
    assert_eq!(alternatives("v2 ")[0], ["v2", "v+2 95"]);
}

#[test]
fn compounds_are_taken_apart_but_not_numbers() {
    let parts = |text| {
        let terms = understand_in_parts(text, Typing::InProgress, &words());
        terms.map(|terms| {
            show(&terms)
                .into_iter()
                .map(|mut term| term.remove(0))
                .collect::<Vec<_>>()
        })
    };
    let some = |parts: &[&str]| Some(parts.iter().map(|part| (*part).to_owned()).collect());
    assert_eq!(parts("restore-wifi now"), some(&["restore", "wifi", "now"]));
    assert_eq!(parts("app-v2.4.1"), some(&["app", "v2+4+1"]));
    assert_eq!(
        parts("postgres-16.2-upgrade"),
        some(&["postgres", "16+2", "upgrade"])
    );
    assert_eq!(parts("emma/liam"), some(&["emma", "liam"]));
    assert_eq!(parts("emma/東京都"), some(&["emma", "東京+京都"]));
    for text in [
        "2026-03-14",
        "18,000",
        "3月",
        "10.0.0.1",
        "restore wifi",
        "\"wi-fi\"",
        "東京都",
    ] {
        assert_eq!(parts(text), None, "{text}");
    }
}

#[test]
fn a_number_that_exists_is_probably_meant() {
    assert_eq!(alternatives("2026")[0][..2], ["2026", "2026* 25"]);
    assert_eq!(alternatives("202")[0][..2], ["202", "202* 70"]);
}

#[test]
fn another_keyboard_layout_is_tried_when_nothing_is_known() {
    let read = |text| typing(text, &words()).reading;
    let other = |text: &str| Reading::OtherLayout(text.to_owned());
    assert_eq!(read("кщфвьфз"), other("roadmap"));
    assert_eq!(read("rfhnf"), other("карта"));
    // One word is known as it is.
    assert_eq!(read("кщфвьфз карта"), Reading::AsTyped);
    // Not all are known on the other layout.
    assert_eq!(read("кщфвьфз йййй"), Reading::AsTyped);
    assert_eq!(alternatives("кщфвьфз ")[0][0], "roadmap");
}

#[test]
fn the_rarest_of_too_many_words_count() {
    let unknown: String = ('a'..='t').map(|c| format!("x{c}y ")).collect();
    let text = format!("router {unknown}");
    let terms = typing(&text, &words());
    assert_eq!(terms.terms.len(), TERMS);
    let typed: Vec<_> = terms.terms.iter().flat_map(|term| &term.typed).collect();
    assert!(typed.iter().all(|word| word.text != "router"));
}

#[test]
fn exclusions_get_no_alternatives() {
    let terms = typing("coffee -restoring -\"wi fi\"", &words());
    let word = |text: &str| Pattern {
        text: text.to_owned(),
        end: WordEnd::Whole,
    };
    assert_eq!(terms.excluded[0], Form::Word(word("restoring")));
    assert_eq!(
        terms.excluded[1],
        Alternative::phrase(&["wi", "fi"], Proof::FULL).form
    );
}

#[test]
fn nothing_to_look_for_is_no_query() {
    for text in ["", " … ", "-draft", "→"] {
        assert_eq!(
            understand(text, Typing::InProgress, &words()),
            None,
            "{text}"
        );
    }
}

proptest! {
    #[test]
    fn what_was_typed_stays_an_alternative(
        typed in prop::collection::vec(
            "[a-z]{1,8}|[0-9]{1,6}|(wi|18|14) (fi|000|march)|18,000|2026-03-14|wi-fi|[а-я]{2,6}|\"[a-z]{2} [a-z]{2}\"", 1..6,
        ),
    ) {
        let text = typed.join(" ");
        let Some(terms) = understand(&text, Typing::InProgress, &words()) else {
            return Ok(());
        };
        let read = match &terms.reading {
            Reading::AsTyped => text.as_str(),
            Reading::OtherLayout(other) => other.as_str(),
        };
        let ParsedQuery::Search(query) = parse_query(read, LastWord::InProgress) else {
            panic!("a query");
        };
        let asked = query.terms();
        prop_assert_eq!(asked.len(), terms.terms.len());
        for (asked, term) in asked.iter().zip(&terms.terms) {
            let first = &term.alternatives[0];
            prop_assert_eq!(first.proof, Proof::FULL);
            match asked.single() {
                Some(word) => {
                    let is_known = words().count(&word.text, WordEnd::Open) > 0;
                    let read = umlauts::read(&word.text).filter(|_| !is_known && asked.quoting == Quoting::Plain);
                    let text = read.unwrap_or_else(|| word.text.clone());
                    prop_assert_eq!(&first.form, &Form::Word(Pattern { end: WordEnd::Whole, text }));
                }
                None => {
                    let mut words = asked.words.clone();
                    words.last_mut().unwrap().pattern.end = WordEnd::Whole;
                    prop_assert_eq!(&first.form, &Form::Phrase(words));
                }
            }
        }
    }
}
