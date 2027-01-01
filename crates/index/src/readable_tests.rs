//! Several people ask one index.

use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::*;
use time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{AccessListId, PageId, SpaceId, UserId};
use zettel_find::{Errors, FirstLetter, Stage, Typing, Vocabulary, WordEnd};

use super::*;
use crate::testing::words_looked_at;
use crate::{Asker, Broken, Comments, Coverage, Filters, Index, Opened, Order, Page, Version};

fn id(number: u32) -> Uuid {
    Uuid::from_u128(number.into())
}

fn page<'a>(
    number: u32,
    list: u32,
    title: &'a str,
    body: &'a [zettel_text::Block<'a>],
) -> Page<'a> {
    let time = OffsetDateTime::UNIX_EPOCH.into();
    Page {
        id: PageId(id(number)),
        version: Version(id(number)),
        list: AccessListId(id(list)),
        space: SpaceId(id(1)),
        parent: None,
        author: None,
        tags: &[],
        edited: time,
        created: time,
        title,
        names: &[],
        body,
        comments: &[],
        comments_given: Coverage::Whole,
    }
}

fn text(text: &str) -> [zettel_text::Block<'_>; 1] {
    [zettel_text::Block {
        kind: zettel_text::BlockKind::Text,
        text,
    }]
}

fn lists(numbers: impl IntoIterator<Item = u32>) -> ReadableLists {
    ReadableLists::new(
        numbers.into_iter().map(|number| AccessListId(id(number))),
        Comments::Told,
    )
}

fn asker() -> Asker {
    Asker {
        user: UserId(id(1)),
        now: OffsetDateTime::UNIX_EPOCH.into(),
        own: std::iter::empty().collect(),
    }
}

/// Everything that a search gives, and how much work it was.
fn everything(view: &ReadableView, text: &str) -> Result<String, Broken> {
    let (filters, asker) = (Filters::default(), asker());
    let mut search = view.search(text, Typing::InProgress, &filters, &asker)?;
    let mut all = format!("{:?}", search.steps().terms());
    while let Some(step) = search.next(0)? {
        let candidates = search.find(&step)?.next_candidates()?;
        all += &format!("{:?} {candidates:?}\n", step.stage);
    }
    let newest = view.by_date(&filters, &asker, Order::EditedNewest, None, 9)?;
    Ok(format!("{all} {newest:?} {}", view.effort()))
}

/// Nothing is remembered, or next to nothing.
const TIGHT: Limits = Limits {
    people: 2,
    answers: 3,
    effort: MOST,
    waiting: 100,
};

/// A change, and then somebody searches.
#[derive(Debug, Clone)]
enum Turn {
    Put(u32, u32, usize),
    Remove(u32),
    Commit,
    /// Somebody asks for a text, while some pages have just been taken from them.
    Search(usize, usize, BTreeSet<u32>),
}

const TITLES: [&str; 6] = [
    "Winter garden",
    "Garden plan for winter",
    "Marigold",
    "Mary and the marigolds",
    "Wintre",
    "Gardener",
];
const TEXTS: [&str; 7] = [
    "arden",
    "winter garden mary winter \"garden pl",
    "garden",
    "win",
    "marigolt ",
    "the winter garden pl",
    "\"garden plan\" -mary",
];

fn turns() -> impl Strategy<Value = Vec<Turn>> {
    let taken = prop_oneof![
        1 => Just(BTreeSet::new()),
        1 => prop::collection::btree_set(0..15_u32, 0..9),
    ];
    let turn = prop_oneof![
        3 => (0..15_u32, 0..4_u32, 0..TITLES.len()).prop_map(|(page, list, title)| Turn::Put(page, list, title)),
        1 => (0..15_u32).prop_map(Turn::Remove),
        2 => Just(Turn::Commit),
        4 => (0..8_usize, 0..TEXTS.len(), taken).prop_map(|(person, text, taken)| Turn::Search(person, text, taken)),
    ];
    prop::collection::vec(turn, 1..60)
}

/// What each of eight people can read: any of three lists. Nobody reads the fourth.
fn of_person(person: usize) -> impl Iterator<Item = u32> {
    (0..3_u32).filter(move |list| person & (1 << list) != 0)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(60))]

    /// Whoever asks, and whatever was asked before by others, the answer is that of an index with only
    /// what this person can read.
    #[test]
    fn each_person_is_answered_as_if_alone(turns in turns(), is_tight in any::<bool>()) {
        let limits = if is_tight { TIGHT } else { Limits::default() };
        let index = Index::in_memory().unwrap().with_limits(limits);
        let mut writer = index.writer().unwrap();
        let mut pages: BTreeMap<u32, (u32, usize)> = BTreeMap::new();
        let mut stored = BTreeMap::new();
        for turn in turns {
            match turn {
                Turn::Put(number, list, title) => {
                    writer.put(&page(number, list, TITLES[title], &text(TITLES[title]))).unwrap();
                    pages.insert(number, (list, title));
                }
                Turn::Remove(number) => {
                    writer.remove(PageId(id(number))).unwrap();
                    pages.remove(&number);
                }
                Turn::Commit => {
                    writer.commit().unwrap();
                    stored.clone_from(&pages);
                }
                Turn::Search(person, asked, taken) => {
                    let own = Index::in_memory().unwrap();
                    let mut other = own.writer().unwrap();
                    let is_own = |list| of_person(person).any(|own| own == list);
                    let is_left = |number, list| is_own(list) && !taken.contains(number);
                    for (number, (list, title)) in stored.iter().filter(|(number, (list, _))| is_left(*number, *list)) {
                        other.put(&page(*number, *list, TITLES[*title], &text(TITLES[*title]))).unwrap();
                    }
                    other.commit().unwrap();
                    let taken = taken.iter().map(|number| PageId(id(*number))).collect();
                    let ask = |index: &Index, without| {
                        let readable = lists(of_person(person));
                        let view = index.view_without(&readable, without, People::default()).unwrap();
                        everything(&view, TEXTS[asked]).unwrap()
                    };
                    let (found, alone) = (ask(&index, &taken), ask(&own, &HashSet::new()));
                    let same = found.bytes().zip(alone.bytes()).take_while(|(a, b)| a == b).count();
                    let rest = |all: &str| all[same.saturating_sub(80)..].chars().take(300).collect::<String>();
                    prop_assert!(found == alone, "{}\n{}", rest(&found), rest(&alone));
                }
            }
        }
    }
}

#[test]
fn no_more_is_remembered_than_there_is_room_for() {
    let index = Index::in_memory().unwrap().with_limits(TIGHT);
    let mut writer = index.writer().unwrap();
    for number in 0..40 {
        writer
            .put(&page(number, number, "Winter garden", &[]))
            .unwrap();
    }
    writer.commit().unwrap();
    let views = Arc::clone(&index.views);
    for person in 0..30 {
        let view = index.view(&lists(0..person), People::default()).unwrap();
        everything(&view, "winter gard").unwrap();
        assert!(view.answers_remembered() <= TIGHT.answers);
        assert!(views.known.lock().unwrap().len() <= TIGHT.people);
    }
    let of = |views: &Views| -> Vec<usize> {
        views
            .known
            .lock()
            .unwrap()
            .iter()
            .map(|(lists, _)| lists.iter().count())
            .collect()
    };
    assert_eq!(of(&views), [28, 29]);
    index.view(&lists(0..28), People::default()).unwrap();
    index.view(&lists(0..5), People::default()).unwrap();
    assert_eq!(of(&views), [28, 5]);
}

/// A writer that is given very much stores some of it before anybody says so. That is a whole index too.
#[test]
fn what_is_stored_in_between_can_be_opened() {
    let folder = tempfile::tempdir().unwrap();
    let index = Index::create(folder.path()).unwrap().with_limits(TIGHT);
    let mut writer = index.writer().unwrap();
    for number in 0..60 {
        writer.put(&page(number, 1, "Winter garden", &[])).unwrap();
    }
    drop(writer);
    drop(index);
    let Opened::Ready(index) = Index::open(folder.path()) else {
        panic!("it is whole");
    };
    let stored = index.stored().unwrap().len();
    assert!((50..60).contains(&stored), "{stored}");
}

/// Words that begin like "marigold", or are nearly that. There are `count` of them, all different.
fn many_words(count: usize) -> String {
    let letter = |number: usize| char::from(b'a' + u8::try_from(number % 26).unwrap());
    let word = |number: usize| {
        let end: String = [1, 26, 676, 17_576]
            .map(|unit| letter(number / unit))
            .iter()
            .collect();
        match number % 3 {
            0 => format!("mar{end} "),
            1 => format!("mar{}gold{} ", letter(number / 3), letter(number / 78)),
            _ => format!("s{end} "),
        }
    };
    (0..count).map(word).collect()
}

/// An index in one file with a few pages, and more that nobody reads who asks.
fn with_hidden(hidden: usize, limits: Limits) -> Index {
    let index = Index::in_memory().unwrap().with_limits(limits);
    let mut writer = index.writer().unwrap();
    for number in 0..30 {
        let of_page = format!("marigolds and margins, number {number}, {}", many_words(40));
        writer
            .put(&page(
                number,
                number % 3,
                "Market in March",
                &text(&of_page),
            ))
            .unwrap();
    }
    let others = many_words(20_000);
    for number in 0..u32::try_from(hidden).unwrap() {
        let title = format!("Marble {number} {}", &others[..200]);
        writer
            .put(&page(1_000 + number, 7, &title, &text(&others)))
            .unwrap();
    }
    writer.commit().unwrap();
    index
}

const ASKED: [&str; 10] = [
    "mar",
    "marg",
    "m",
    "marigolt ",
    "margold",
    "week mar",
    "\"and mar",
    "marigolds and mar",
    "market mar",
    "s maro mari mara ",
];

/// The time that a search takes must not tell of pages that the person cannot read, so it looks at the same
/// words, and does the same work.
#[test]
fn a_search_does_not_look_at_the_words_of_others() {
    let (alone, others) = (
        with_hidden(0, Limits::default()),
        with_hidden(8, Limits::default()),
    );
    for text in ASKED {
        let ask = |index: &Index| {
            let view = index.view(&lists([0, 1, 2, 9]), People::default()).unwrap();
            words_looked_at();
            (everything(&view, text).unwrap(), words_looked_at())
        };
        let (expected, found) = (ask(&alone), ask(&others));
        assert!(expected == found, "{text}: {} and {}", expected.1, found.1);
        // So short a beginning is looked up like a word.
        assert!(expected.1 > 0 || text.len() < 4, "{text}");
    }
}

#[test]
fn a_search_gives_up_only_because_of_what_the_person_can_read() {
    let mut given_up = 0;
    for effort in [10, 200, 2_000, 5_000, 20_000, 100_000] {
        let limits = Limits {
            effort,
            ..Limits::default()
        };
        let (alone, others) = (with_hidden(0, limits), with_hidden(8, limits));
        for text in ASKED {
            let ask = |index: &Index, lists: &ReadableLists| {
                let view = index.view(lists, People::default()).unwrap();
                match everything(&view, text) {
                    Ok(found) => Some(found),
                    Err(Broken::TooMuch) => None,
                    Err(other) => panic!("{other:?}"),
                }
            };
            let of_this_person = lists([0, 1, 2]);
            let expected = ask(&alone, &of_this_person);
            assert_eq!(ask(&others, &of_this_person), expected, "{text} {effort}");
            given_up += usize::from(expected.is_none());
        }
    }
    assert!((9..45).contains(&given_up), "{given_up}");
}

/// What waits is stored once it is much, and nobody has to say so. A page with a comment is written twice.
#[test]
fn a_page_with_a_comment_waits_as_two() {
    let is_stored = |comments: &[&str]| {
        let index = Index::in_memory().unwrap().with_limits(TIGHT);
        let mut writer = index.writer().unwrap();
        let sixty = text("marigolds, and more marigolds, and marigolds beside them all");
        let page = page(1, 1, "", &sixty);
        writer.put(&Page { comments, ..page }).unwrap();
        // Whatever still waits is lost.
        writer.close().unwrap();
        let view = index.view(&lists([1]), People::default()).unwrap();
        view.count("marigolds", WordEnd::Whole) == 1
    };
    assert!(!is_stored(&[]));
    assert!(is_stored(&["ah"]));
}

/// Whichever list comes first, and however the pages are spread over the files.
#[test]
fn the_first_words_of_a_beginning_are_those_of_all_lists() {
    let index = Index::in_memory().unwrap();
    let mut writer = index.writer().unwrap();
    let words =
        |start: &str| -> Vec<String> { (0..90).map(|n| format!("{start}{n:02}x")).collect() };
    let starts = ["marb", "mara", "conb", "cona"].map(words);
    for (number, list, words) in [
        (1, 1, [&starts[0], &starts[3]]),
        (2, 2, [&starts[1], &starts[2]]),
        (3, 9, [&words("mar"), &words("con")]),
    ] {
        let of_page = words.map(|words| words.join(" ")).join(" ");
        writer
            .put(&page(number, list, "", &text(&of_page)))
            .unwrap();
        if number == 1 {
            writer.commit().unwrap();
        }
    }
    writer.commit().unwrap();
    let view = index.view(&lists([1, 2]), People::default()).unwrap();
    for (start, first) in [
        ("mar", &starts[1]),
        ("con", &starts[3]),
        ("marb", &starts[0]),
    ] {
        assert_eq!(*view.beginning_with(start).unwrap(), first[..64], "{start}");
    }
}

#[test]
fn similar_words_are_remembered_with_the_errors_they_were_asked_for() {
    let index = Index::in_memory().unwrap();
    let mut writer = index.writer().unwrap();
    writer
        .put(&page(1, 1, "Marigold marigods morigel", &[]))
        .unwrap();
    writer.commit().unwrap();
    let similar = |asked: &[(Errors, WordEnd)]| {
        let view = index.view(&lists([1]), People::default()).unwrap();
        let found = asked.iter().map(|(most, end)| {
            let found = view.similar("marigol", *most, *end, FirstLetter::Same);
            found.into_iter().map(|found| found.word).collect()
        });
        found.collect::<Vec<Vec<String>>>()
    };
    let asked = [Errors::One, Errors::Two]
        .into_iter()
        .flat_map(|most| [WordEnd::Whole, WordEnd::Open].map(|end| (most, end)));
    let asked: Vec<_> = asked.collect();
    // Whatever was asked before.
    let alone: Vec<_> = asked.iter().flat_map(|one| similar(&[*one])).collect();
    assert_eq!(similar(&asked), alone);
    let backwards: Vec<_> = asked.iter().rev().copied().collect();
    assert_eq!(
        similar(&backwards).into_iter().rev().collect::<Vec<_>>(),
        alone
    );
    assert!(alone[0].len() < alone[2].len(), "{alone:?}");
}

/// One page can have a word so often that reading its places is all the work there is.
#[test]
fn places_on_a_page_are_work_too() {
    let index = Index::in_memory().unwrap();
    let mut writer = index.writer().unwrap();
    let often = "ab cd ".repeat(5_000);
    writer.put(&page(1, 1, "Log", &text(&often))).unwrap();
    writer.commit().unwrap();
    let work = |asked| {
        let view = index.view(&lists([1]), People::default()).unwrap();
        everything(&view, asked).unwrap();
        view.effort()
    };
    assert!(work("log ") < 100, "{}", work("log "));
    assert!(work("\"ab cd\"") > 10_000, "{}", work("\"ab cd\""));
}

/// Of each page once, and as it was written last.
#[test]
fn an_index_says_on_which_list_it_has_a_page() {
    let index = Index::in_memory().unwrap();
    let mut writer = index.writer().unwrap();
    for (number, list) in [(1, 1), (2, 2), (3, 2)] {
        writer.put(&page(number, list, "Log", &[])).unwrap();
    }
    writer.commit().unwrap();
    writer.put(&page(1, 3, "Log", &[])).unwrap();
    writer.remove(PageId(id(3))).unwrap();
    writer.commit().unwrap();
    let mut stored = index.stored().unwrap();
    stored.sort_by_key(|it| it.page);
    let on: Vec<_> = stored.iter().map(|it| (it.page.0, it.list.0)).collect();
    assert_eq!(on, [(id(1), id(3)), (id(2), id(2))]);
}

/// Of a page that is far too long only the beginning is indexed, and a search says so.
#[test]
fn a_page_in_part_says_so() {
    let index = Index::in_memory().unwrap();
    let mut writer = index.writer().unwrap();
    let numbers: String = (0..210_000).map(|number| format!("n{number} ")).collect();
    let end = [&text(&numbers)[..], &text("zebra")].concat();
    let put = [
        writer.put(&page(1, 1, "Log", &end)).unwrap(),
        writer
            .put(&page(2, 1, "Log of Friday", &text("zebra")))
            .unwrap(),
    ];
    assert_eq!(put, [Coverage::InPart, Coverage::Whole]);
    writer.commit().unwrap();
    let view = index.view(&lists([1]), People::default()).unwrap();
    let (filters, asker) = (Filters::default(), asker());
    let found = |text| {
        let mut search = view
            .search(text, Typing::Finished, &filters, &asker)
            .unwrap();
        let step =
            std::iter::from_fn(|| search.next(0).unwrap()).find(|step| step.stage == Stage::Typed);
        let candidates = search
            .find(&step.unwrap())
            .unwrap()
            .next_candidates()
            .unwrap();
        let mut of: Vec<_> = candidates
            .iter()
            .map(|found| (found.page.0.as_u128(), found.coverage))
            .collect();
        of.sort_by_key(|found| found.0);
        of
    };
    assert_eq!(found("log"), [(1, Coverage::InPart), (2, Coverage::Whole)]);
    assert_eq!(found("zebra"), [(2, Coverage::Whole)]);
    assert_eq!(found("n40000"), [(1, Coverage::InPart)]);
}

/// The text comes first, and then the newest of what people say. Whoever is not told of comments is told nothing of it.
#[test]
fn comments_have_the_room_that_the_text_leaves() {
    let long = "word ".repeat(zettel_text::SEARCHED_TEXT / 10);
    let (body, filler) = (text(&long), long.as_str());
    let all = ["zebra", filler, "giraffe"];
    let short = text("short");
    let pages = [
        Page {
            comments: &all,
            ..page(1, 1, "Log", &body)
        },
        Page {
            comments: &all,
            ..page(2, 1, "Log", &short)
        },
        // What did not fit was left out before.
        Page {
            comments_given: Coverage::InPart,
            ..page(3, 1, "Log", &short)
        },
    ];
    let index = Index::in_memory().unwrap();
    let mut writer = index.writer().unwrap();
    let put = pages.each_ref().map(|page| writer.put(page).unwrap());
    assert_eq!(put, [Coverage::InPart, Coverage::Whole, Coverage::InPart]);
    writer.commit().unwrap();
    let found = |text, told| {
        let lists = ReadableLists::new([AccessListId(id(1))], told);
        let view = index.view(&lists, People::default()).unwrap();
        let (filters, asker) = (Filters::default(), asker());
        let mut search = view
            .search(text, Typing::Finished, &filters, &asker)
            .unwrap();
        let step =
            std::iter::from_fn(|| search.next(0).unwrap()).find(|step| step.stage == Stage::Typed);
        let mut matches = search.find(&step.unwrap()).unwrap();
        let mut of: Vec<_> = matches
            .next_candidates()
            .unwrap()
            .iter()
            .map(|found| (found.page.0.as_u128(), found.coverage))
            .collect();
        of.sort_by_key(|found| found.0);
        of
    };
    let (part, whole) = (Coverage::InPart, Coverage::Whole);
    assert_eq!(found("giraffe", Comments::Told), [(1, part), (2, whole)]);
    assert_eq!(found("zebra", Comments::Told), [(2, whole)]);
    assert_eq!(
        found("log", Comments::Told),
        [(1, part), (2, whole), (3, part)]
    );
    assert_eq!(
        found("log", Comments::Withheld),
        [(1, whole), (2, whole), (3, whole)]
    );
}
