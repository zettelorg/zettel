use proptest::prelude::*;

use super::*;
use crate::constants::TITLES_FOUND;

fn row(number: u32, title: &str) -> TitleRow {
    TitleRow {
        number,
        title: title.to_owned(),
        names: Vec::new(),
        age: Days::new(1_000.0),
        above: None,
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
            above: None,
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

#[test]
fn an_unfinished_compound_is_not_complete() {
    let mut index = index(&[
        "Release 2.4.1 notes",
        "Host 10.0.0.1 and more",
        "A follow-up call",
    ]);
    let newer = [
        "2.4.10",
        "2.4.11",
        "2.4.12",
        "2.4.13",
        "10.0.0.12",
        "10.0.0.13",
        "follow-ups",
    ];
    let newer = (3..).zip(newer).map(|(number, title)| TitleRow {
        age: Days::new(0.0),
        above: None,
        ..row(number, title)
    });
    index.patch(newer, []);
    assert_eq!(found(&index, "2.4.1"), [0, 3, 4, 5, 6]);
    assert_eq!(found(&index, "10.0.0.1")[0], 1);
    assert_eq!(found(&index, "follow-up")[0], 2);
}

#[test]
fn a_title_that_lacks_a_common_word_is_not_fully_what_was_typed() {
    let index = index(&[
        "Budget",
        "IT budget plan 2026",
        "Paint",
        "How to paint the garden fence",
        "Tickets",
        "The Who tickets for May",
    ]);
    assert_eq!(found(&index, "it budget"), [1, 0]);
    assert_eq!(found(&index, "how to paint"), [3, 2]);
    assert_eq!(found(&index, "the who tickets")[0], 5);
}

#[test]
fn words_between_slashes_can_be_apart() {
    let index = index(&["Liam and Emma", "Emma/Liam", "大阪と東京都", "1/2 finals"]);
    assert_eq!(found(&index, "emma/liam"), [1, 0]);
    assert_eq!(found(&index, "東京都/大阪"), [2]);
    assert_eq!(found(&index, "2/1"), NONE);
}

#[test]
fn capitals_and_yo_are_found_on_the_wrong_layout() {
    let index = index(&[
        "Библиотека",
        "Ёлка",
        "Объём работ",
        "Экономика",
        "Юг",
        "Хобби",
        "Журнал",
        "Annual report",
        "Report annual",
    ]);
    for (typed, number) in [
        ("<b,kbjntrf", 0),
        (",b,kbjntrf", 0),
        ("~krf", 1),
        ("`krf", 1),
        ("J,]`v hf,jn", 2),
        ("\"rjyjvbrf", 3),
        (">u", 4),
        ("{j,,b", 5),
        (":ehyfk", 6),
        // Quotes keep their meaning in both directions.
        ("Эфттгфд кузщкеЭ", 7),
        ("@Библиотека", 0),
        ("@,b,kbjntrf@", 0),
    ] {
        assert_eq!(found(&index, typed), [number], "{typed}");
    }
}

/// `count` titles with the number at `*`.
fn many(count: u32, title: &str) -> impl Iterator<Item = String> {
    (0..count).map(move |number| title.replace('*', &number.to_string()))
}

/// An index of more titles than are scored, with these at the end. The numbers count from there.
fn crowded(crowd: impl Iterator<Item = String>, titles: &[&str]) -> (TitleIndex, u32) {
    let mut index = TitleIndex::default();
    let crowd: Vec<String> = crowd.collect();
    let first = u32::try_from(crowd.len()).unwrap();
    let titles = crowd
        .iter()
        .map(String::as_str)
        .chain(titles.iter().copied());
    index.replace((0..).zip(titles).map(|(number, title)| row(number, title)));
    (index, first)
}

#[test]
fn a_crowd_never_hides_a_phrase() {
    let days = (0..3_000).map(|n| format!("2025-{:02}-{:02} 14 of 03", n % 12 + 1, n % 28 + 1));
    let titles = [
        "The annual, a long report about 2.4.1",
        "Annual report and more",
        "東京都 a b c",
        "Run 2.4.1 a b",
    ];
    let crowd = days
        .chain(many(3_000, "Annual * report"))
        .chain(many(3_000, "東京 * 京都"))
        .chain(many(3_000, "2 * 4 1"));
    let (index, first) = crowded(crowd, &titles);
    assert_eq!(found(&index, "\"annual report\"")[0], first + 1);
    assert_eq!(found(&index, "東京都")[0], first + 2);
    assert_eq!(found(&index, "2.4.1 run")[0], first + 3);
}

#[test]
fn excluded_titles_take_no_places() {
    let (index, first) = crowded(
        many(1_500, "Rechnung bezahlt"),
        &["Rechnung vom Klempner und noch mehr"],
    );
    assert_eq!(found(&index, "rechnung -bezahlt"), [first]);
}

#[test]
fn common_words_decide_between_titles() {
    let index = index(&[
        "Letters to Dad",
        "Letters from Dad",
        "Who is who",
        "The Who",
        "Plan A",
        "Plan B for spring",
        "Todo",
        "To the lake",
    ]);
    assert_eq!(found(&index, "letters from dad")[..2], [1, 0]);
    assert_eq!(found(&index, "the who")[..2], [3, 2]);
    assert_eq!(found(&index, "plan b")[..2], [5, 4]);
    assert_eq!(found(&index, "to do")[0], 6);
    // They are never required.
    assert_eq!(found(&index, "how to plan the spring")[0], 5);
}

#[test]
fn a_digit_is_a_beginning() {
    let index = index(&["Garden 2022", "Release 6.15.2", "Garden"]);
    for typed in ["garden 2", "garden 20", "garden 202", "garden 2022"] {
        assert_eq!(found(&index, typed)[0], 0, "{typed}");
    }
    assert_eq!(found(&index, "2"), [1, 0]);
}

#[test]
fn a_compound_can_be_taken_apart() {
    let index = index(&[
        "Upgrade of Kubernetes",
        "Postgres 17 upgrade",
        "Password for the wifi",
        "Wi-Fi password",
    ]);
    assert_eq!(found(&index, "kubernets-upgrade")[0], 0);
    assert_eq!(found(&index, "postgres-upgrade")[0], 1);
    assert_eq!(found(&index, "wifi-password")[..2], [3, 2]);
    assert_eq!(found(&index, "postgres-17-upgrade"), [1]);
}

#[test]
fn letters_and_digits_can_be_written_apart() {
    let index = index(&[
        "Release 2.4.1",
        "Release v2.5.0",
        "Raspberry Pi 5",
        "VLAN 10",
        "VLAN 20",
        "VLAN30",
    ]);
    assert_eq!(found(&index, "v2.4.1"), [0]);
    assert_eq!(found(&index, "2.5.0"), [1]);
    assert_eq!(found(&index, "release v2.4.1")[0], 0);
    assert_eq!(found(&index, "pi5")[0], 2);
    assert_eq!(found(&index, "vlan20")[0], 4);
    assert_eq!(found(&index, "vlan 30")[0], 5);
}

#[test]
fn a_text_is_a_title_before_it_is_a_query() {
    let index = index(&[
        "Notes - Emma -old",
        "Notes - Emma",
        "-draft",
        "Say \"hello\" -\"to all\"",
        "Coffee -java",
        "Coffee java",
        "Draft",
    ]);
    assert_eq!(found(&index, "Notes - Emma -old"), [0, 1]);
    assert_eq!(found(&index, "notes - emma  -ol"), [0, 1]);
    assert_eq!(found(&index, "-draft"), [2]);
    assert_eq!(found(&index, "Say \"hello\" -\"to all\""), [3]);
    // What is excluded and not written like that stays out.
    assert_eq!(found(&index, "coffee -java"), [4]);
}

#[test]
fn a_whole_title_comes_first_whatever_else_speaks_for_another() {
    let mut index = index(&["Plan", "Plan for today"]);
    let visits = Visits::new(1e6, Days::new(0.0));
    index.patch(
        [TitleRow {
            age: Days::new(0.0),
            above: None,
            ..row(1, "Plan for today")
        }],
        [],
    );
    index.personal([(1, visits)], [1]);
    assert_eq!(found(&index, "plan"), [0, 1]);
    assert_eq!(found(&index, "pla"), [1, 0]);
}

#[test]
fn emoji_are_words_that_only_decorate() {
    let index = index(&[
        "🎄 Christmas",
        "Christmas list",
        "🎄🎁 Presents 👍🏽",
        "Presents",
    ]);
    assert_eq!(found(&index, "🎄"), [0, 2]);
    assert_eq!(found(&index, "🎄 presents")[0], 2);
    assert_eq!(found(&index, "👍"), [2]);
    assert_eq!(found(&index, "christmas"), [0, 1]);
    assert_eq!(found(&index, "presents"), [3, 2]);
}

#[test]
fn very_long_words_do_no_harm() {
    let long = "x".repeat(400);
    let index = index(&[&long, &format!("{long} plan"), &"ab-".repeat(200)]);
    assert_eq!(found(&index, &long), [0, 1]);
    assert_eq!(found(&index, &format!("y{}", &long[..252])).len(), 2);
    assert_eq!(found(&index, &"ab-".repeat(200))[0], 2);
    assert_eq!(found(&index, "xx")[0], 0);
}

#[test]
fn exclusions_count_for_every_name() {
    let mut index = index(&["Coffee"]);
    index.patch(
        [TitleRow {
            names: vec!["Espresso".to_owned()],
            ..row(0, "Coffee")
        }],
        [],
    );
    assert_eq!(found(&index, "coffee"), [0]);
    assert_eq!(found(&index, "coffee -espresso"), NONE);
}

#[test]
fn places_of_removed_rows_are_used_again() {
    let mut index = index(&["Plan", "Garden"]);
    for number in 2..50 {
        index.patch([row(number, "Kitchen")], [number - 1]);
    }
    assert_eq!(index.rows.len(), 2);
    assert_eq!(
        (found(&index, "kitchen"), found(&index, "plan")),
        (vec![49], vec![0])
    );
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
    #![proptest_config(ProptestConfig::with_cases(12))]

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

/// Rows with a page above them: `(title, above)`, numbered from 0, all of the same age.
fn tree(rows: &[(&str, Option<u32>)]) -> TitleIndex {
    let mut index = TitleIndex::default();
    index.replace((0..).zip(rows).map(|(number, (title, above))| TitleRow {
        above: *above,
        ..row(number, title)
    }));
    index
}

#[test]
fn of_two_equal_pages_the_one_below_what_was_typed_comes_first() {
    // Two pages called the same, in different places. Without a word about the place the lower
    // number decides; with one, the page below it does.
    let index = tree(&[
        ("Kitchen", None),
        ("Website", None),
        ("Meeting notes", Some(0)),
        ("Meeting notes", Some(1)),
        ("Launch", Some(1)),
        ("Meeting notes", Some(4)),
    ]);
    assert_eq!(found(&index, "meeting"), [2, 3, 5]);
    assert_eq!(found(&index, "meeting notes"), [2, 3, 5]);
    // After the page that is called so: both under "Website" before the one under "Kitchen",
    // however deep.
    assert_eq!(found(&index, "website meeting"), [1, 3, 5, 2]);
    assert_eq!(found(&index, "kitchen meeting"), [0, 2, 3, 5]);
}

#[test]
fn what_is_above_a_page_only_decides_between_equal_pages() {
    let mut index = tree(&[
        ("Website", None),
        ("Meeting notes", Some(0)),
        ("Meeting notes", None),
        ("Website meeting", None),
    ]);
    // A title that has both words is a better answer than a page below one of them, and the
    // page below "Website" comes before its equal that is somewhere else.
    assert_eq!(found(&index, "website meeting"), [3, 0, 1, 2]);
    // And a page nobody is below is not found by a word of what is above another.
    assert_eq!(found(&index, "website"), [0, 3]);
    // The person opens the other page often: that counts for more than its place.
    index.personal([(2, Visits::new(9.0, Days::new(0.0)))], []);
    let listed = found(&index, "website meeting");
    let place = |number: u32| listed.iter().position(|listed| *listed == number);
    assert!(place(2) < place(1), "{listed:?}");
}

#[test]
fn pages_that_are_above_each_other_end_the_search_all_the_same() {
    let index = tree(&[
        ("Meeting notes", Some(1)),
        ("Meeting notes", Some(0)),
        ("Meeting notes", Some(9)),
    ]);
    assert_eq!(found(&index, "website meeting"), [0, 1, 2]);
}

#[test]
fn among_more_equal_pages_than_are_shown_those_below_what_was_typed_are_kept() {
    let mut rows = vec![("Website", None)];
    rows.extend((0..TITLES_FOUND * 2).map(|_| ("Meeting notes", None)));
    rows.push(("Meeting notes", Some(0)));
    let index = tree(&rows);
    let last = u32::try_from(rows.len() - 1).unwrap_or(u32::MAX);
    let listed = found(&index, "website meeting");
    assert_eq!(listed.len(), TITLES_FOUND);
    assert_eq!(
        listed.iter().position(|number| *number == last),
        Some(1),
        "{listed:?}"
    );
}
