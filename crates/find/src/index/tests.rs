use proptest::prelude::*;

use super::*;
use crate::constants::TITLES_FOUND;

fn row(number: u32, title: &str) -> TitleRow {
    TitleRow {
        number,
        title: title.to_owned(),
        names: Vec::new(),
        age: Days::new(1_000.0),
    }
}

/// An index of these titles, numbered from 0.
fn index(titles: &[&str]) -> TitleIndex {
    let mut index = TitleIndex::default();
    index.replace((0..).zip(titles).map(|(number, title)| row(number, title)));
    index
}

fn found(index: &TitleIndex, text: &str) -> Vec<u32> {
    index.search(text).iter().map(|hit| hit.number).collect()
}

const NONE: [u32; 0] = [];

#[test]
fn titles_are_found_while_they_are_typed() {
    let index = index(&[
        "Backup and restore",
        "Restore a page",
        "Release checklist",
        "Café menu",
    ]);
    assert_eq!(found(&index, "r"), [2, 1, 0]);
    // Few titles have both words, so those with one of them follow.
    assert_eq!(found(&index, "restore ba"), [0, 1]);
    assert_eq!(found(&index, "restoring"), [1, 0]);
    assert_eq!(found(&index, "lease"), [2]);
    assert_eq!(found(&index, "CAFE"), [3]);
    assert_eq!(found(&index, "chekclist"), [2]);
    assert_eq!(found(&index, "zebra"), NONE);
}

#[test]
fn titles_in_other_scripts_are_found() {
    let index = index(&[
        "東京都の会議",
        "Дорожная карта",
        "ジョンのメモ",
        "학교 숙제",
        "京都",
    ]);
    assert_eq!(found(&index, "東京"), [0]);
    assert_eq!(found(&index, "東"), [0]);
    assert_eq!(found(&index, "京都"), [4, 0]);
    assert_eq!(found(&index, "会議"), [0]);
    assert_eq!(found(&index, "メモ"), [2]);
    assert_eq!(found(&index, "학교"), [3]);
    assert_eq!(found(&index, "карт"), [1]);
    assert_eq!(found(&index, "дорожную"), [1]);
    assert_eq!(found(&index, "rfhnf"), [1]);
}

#[test]
fn words_are_left_out_when_little_is_found() {
    let index = index(&[
        "Garden plan",
        "Garden party",
        "House plan",
        "Party list",
        "Garden house plan",
    ]);
    assert_eq!(found(&index, "garden plan "), [0, 4, 1, 2]);
    let four = found(&index, "garden plan unknown things ");
    assert_eq!(four.first(), Some(&0));
}

#[test]
fn an_excluded_title_is_never_found() {
    let index = index(&["Coffee machine", "Espresso machine", "Machine for espresso"]);
    assert_eq!(found(&index, "machine -\"espresso machine\""), [2, 0]);
    assert_eq!(found(&index, "machine -espresso"), [0]);
    assert_eq!(found(&index, "machien -espresso"), [0]);
}

#[test]
fn what_is_typed_is_never_a_pattern() {
    let index = index(&["Plan (a|b)* 100%", "Other"]);
    for text in ["(a|b)*", "100%", "plan \\", "plan [", "plan .*"] {
        assert_eq!(found(&index, text), [0], "{text}");
    }
    for text in [".*", "%", "*", "", "-other", "\""] {
        assert_eq!(found(&index, text), NONE, "{text}");
    }
}

#[test]
fn equal_titles_are_in_the_order_of_their_numbers() {
    let mut index = TitleIndex::default();
    index.replace([9, 2, 5].map(|number| row(number, "Weekly notes")));
    assert_eq!(found(&index, "weekly"), [2, 5, 9]);
    index.patch([row(2, "Weekly notes"), row(3, "Weekly notes")], [5]);
    assert_eq!(found(&index, "weekly"), [2, 3, 9]);
}

#[test]
fn recent_and_marked_pages_come_first() {
    let mut index = index(&["Weekly notes"; 4]);
    index.patch(
        [TitleRow {
            age: Days::new(0.0),
            ..row(3, "Weekly notes")
        }],
        [],
    );
    assert_eq!(found(&index, "weekly"), [3, 0, 1, 2]);
    let visits = Visits::new(9.0, Days::new(1.0));
    index.personal([(2, visits), (700, visits)], [1]);
    assert_eq!(found(&index, "weekly"), [2, 1, 3, 0]);
    // It outlives new rows, and is replaced as a whole.
    index.replace((0..4).map(|number| row(number, "Weekly notes")));
    assert_eq!(found(&index, "weekly"), [2, 1, 0, 3]);
    index.personal([], []);
    assert_eq!(found(&index, "weekly"), [0, 1, 2, 3]);
}

#[test]
fn a_page_is_found_by_its_other_names() {
    let mut index = index(&["Annual leave", "Vacation"]);
    let names = ["Time off", "Vacation days"].map(str::to_owned).to_vec();
    index.patch(
        [TitleRow {
            names,
            ..row(0, "Annual leave")
        }],
        [],
    );
    let hits = index.search("vacation");
    let by: Vec<_> = hits.iter().map(|hit| (hit.number, hit.by)).collect();
    assert_eq!(by, [(1, FoundBy::Title), (0, FoundBy::Name(1))]);
    assert_eq!(hits[1].marks, [Mark { start: 0, end: 8 }]);
    // Words of two names do not add up.
    assert_eq!(found(&index, "\"off vacation\""), NONE);
}

#[test]
fn marks_count_as_javascript_does() {
    let title = "🎉 Größe: Wi-Fi, 東京都";
    let index = index(&[title]);
    let marked = |text: &str| -> Vec<String> {
        let units: Vec<u16> = title.encode_utf16().collect();
        let hits = index.search(text);
        let marks = hits.iter().flat_map(|hit| &hit.marks);
        marks
            .map(|mark| String::from_utf16(&units[mark.start as usize..mark.end as usize]).unwrap())
            .collect()
    };
    assert_eq!(marked("grosse"), ["Größe"]);
    assert_eq!(marked("wifi gro"), ["Größe", "Wi", "Fi"]);
    assert_eq!(marked("東"), ["東"]);
    assert_eq!(marked("東京都"), ["東京都"]);
    assert_eq!(marked("größte"), ["Größe"]);
}

#[test]
fn there_are_never_too_many_hits() {
    let mut index = TitleIndex::default();
    index.replace((0..5_000).map(|number| row(number, &format!("Note {number}"))));
    let hits = found(&index, "note");
    assert_eq!(hits.len(), TITLES_FOUND);
    // Even if more titles match than are scored, the one that is meant is among them.
    assert_eq!(found(&index, "note 4321")[0], 4321);
    let visits = Visits::new(9.0, Days::new(1.0));
    index.personal([(4_999, visits)], []);
    assert_eq!(found(&index, "n")[0], 4_999);
}

#[test]
fn a_word_of_a_removed_title_leaves_no_trace() {
    let mut patched = index(&["Budget 2026", "Marigold budget"]);
    patched.patch([], [1]);
    assert_eq!(patched.count("marigold", WordEnd::Open), 0);
    assert_eq!(patched.similar("marigodl", Errors::One, WordEnd::Whole), []);
    assert_eq!(patched.pages(), 1);
    assert_eq!(found(&patched, "marigodl"), NONE);
}

#[test]
fn counts_are_of_pages() {
    let index = index(&["Run run running", "A runner runs", "Wi-Fi"]);
    assert_eq!(index.count("run", WordEnd::Whole), 1);
    assert_eq!(index.count("wifi", WordEnd::Whole), 1);
    assert_eq!(index.count_forms("run"), 3);
    let similar = index.similar("runing", Errors::One, WordEnd::Whole);
    assert_eq!(similar.len(), 1);
    assert_eq!((similar[0].word.as_str(), similar[0].pages), ("running", 1));
}

/// One change of a tree.
#[derive(Debug, Clone)]
enum Step {
    Set(u32, String),
    Remove(u32),
}

fn title() -> impl Strategy<Value = String> {
    let word = prop::sample::select(
        &[
            "plan",
            "plans",
            "garden",
            "wi-fi",
            "wifi",
            "2026-03-14",
            "東京都",
            "Größe",
            "",
        ][..],
    );
    prop::collection::vec(word, 0..4).prop_map(|words| words.join(" "))
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => (0_u32..12, title()).prop_map(|(number, title)| Step::Set(number, title)),
        1 => (0_u32..12).prop_map(Step::Remove),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn patching_is_the_same_as_replacing(steps in prop::collection::vec(step(), 300)) {
        const QUERIES: [&str; 9] = ["p", "plan", "garden pl", "wifi", "wi fi", "14 march", "東", "grösse", "gardne"];
        let mut patched = index(&["Garden plan"]);
        let mut rows = BTreeMap::from([(0, "Garden plan".to_owned())]);
        for step in steps {
            match step {
                Step::Set(number, title) => {
                    patched.patch([row(number, &title)], []);
                    rows.insert(number, title);
                }
                Step::Remove(number) => {
                    patched.patch([], [number]);
                    rows.remove(&number);
                }
            }
            let mut replaced = TitleIndex::default();
            replaced.replace(rows.iter().map(|(number, title)| row(*number, title)));
            for query in QUERIES {
                let hits = patched.search(query);
                prop_assert!(hits.iter().all(|hit| rows.contains_key(&hit.number)));
                prop_assert_eq!(hits, replaced.search(query), "{}", query);
            }
        }
    }
}
