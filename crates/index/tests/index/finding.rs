//! What a person can count on.

use std::collections::{BTreeSet, HashMap};

use zettel_api::{PageId, UserId};
use zettel_find::constants::{CANDIDATES, ROUNDS};
use zettel_find::{Days, Favourite, Share, Stage, Typing, Visits};
use zettel_index::{
    Asker, Candidate, Dated, Filters, Index, LookIn, Order, OwnPage, People, ReadableView,
    Respelling,
};

use crate::support::{Sheet, asker, day, id, index, lists};

fn number(PageId(page): PageId) -> u32 {
    u32::try_from(page.as_u128()).unwrap()
}

fn view(index: &Index) -> ReadableView {
    index.view(&lists([0]), People::default()).unwrap()
}

/// All candidates of a step in order.
fn candidates(view: &ReadableView, asker: &Asker, text: &str, stage: Stage) -> Vec<Candidate> {
    let filters = Filters::default();
    let mut search = view
        .search(text, Typing::InProgress, &filters, asker)
        .unwrap();
    while let Some(step) = search.next(0).unwrap() {
        if step.stage != stage {
            continue;
        }
        let mut matches = search.find(&step).unwrap();
        let mut all = Vec::new();
        while matches.has_more() {
            let next = matches.next_candidates().unwrap();
            assert!(!next.is_empty() && next.len() <= CANDIDATES);
            all.extend(next);
        }
        assert!(matches.next_candidates().unwrap().is_empty());
        return all;
    }
    Vec::new()
}

fn pages(candidates: &[Candidate]) -> Vec<u32> {
    candidates
        .iter()
        .map(|candidate| number(candidate.page))
        .collect()
}

fn typed(index: &Index, text: &str) -> Vec<u32> {
    pages(&candidates(&view(index), &asker(0), text, Stage::Typed))
}

fn with_text(number: u32, title: &str, text: &str) -> Sheet {
    Sheet {
        blocks: vec![String::new(), text.to_owned()],
        ..Sheet::new(number, title)
    }
}

#[test]
fn an_exclusion_means_what_was_typed() {
    let index = index(
        &[
            with_text(1, "Coffee", "about JavaScript"),
            with_text(2, "Coffee", "about java"),
            with_text(3, "Coffee", "an espresso machine"),
            with_text(4, "Coffee", "a machine for espresso"),
            with_text(5, "Coffee", "beans, roasted"),
        ],
        2,
    );
    let typed = |text| BTreeSet::from_iter(typed(&index, text));
    assert_eq!(typed("coffee -java "), BTreeSet::from([1, 3, 4, 5]));
    assert_eq!(
        typed("coffee -\"espresso machine\""),
        BTreeSet::from([1, 2, 4, 5])
    );
    assert_eq!(typed("coffee -roast "), BTreeSet::from([1, 2, 3, 4, 5]));
    assert_eq!(typed("coffee java "), BTreeSet::from([1, 2]));
}

/// Every word is on every page, so only their order tells which page is meant.
#[test]
fn a_page_is_found_by_its_wording_among_thousands() {
    let words = "it who on turned was the moon and when";
    let mut sheets: Vec<Sheet> = (0..3_000)
        .map(|number| with_text(number, "Turned", words))
        .collect();
    let old = |sheet| Sheet {
        edited: -4_000,
        ..sheet
    };
    let told = "it was the moon and he said who turned it on when they left";
    sheets.push(old(with_text(5_000, "Sayings", told)));
    let index = index(&sheets, 3);
    for text in [
        "who turned it on",
        "who turned it on wh",
        "said who turned it on when ",
    ] {
        assert_eq!(typed(&index, text)[0], 5_000, "{text}");
    }
    // Two words and the beginning of the third.
    assert_eq!(typed(&index, "the moon an")[0], 0);
    assert_eq!(typed(&index, "on when the")[0], 5_000);
    // Not in this order, and only two of them side by side.
    assert_ne!(typed(&index, "on it turned who")[0], 5_000);
}

/// Of very many equal pages those with the lowest ids stay, wherever they are in the files. Their places
/// there depend on pages that somebody else wrote and this person cannot read.
#[test]
fn a_step_gives_no_more_than_a_thousand_pages() {
    let count = 6_000;
    // Every number once, in no order.
    let sheets = (0..count).map(|at| with_text(at * 1_777 % count, "Notes", "soup"));
    let index = index(&sheets.collect::<Vec<_>>(), 2);
    let found = typed(&index, "soup");
    assert_eq!(found.len(), CANDIDATES * ROUNDS);
    let first = u32::try_from(found.len()).unwrap();
    assert_eq!(found, (0..first).collect::<Vec<_>>());
}

/// Whatever can rule a page out, or in, is looked at before the cut.
#[test]
fn a_page_is_not_lost_behind_thousands_of_others() {
    let mut sheets: Vec<Sheet> = (0..3_000)
        .map(|number| {
            let text = "bread and butter, butter and bread, butter bread butter";
            with_text(number, "Bread butter", text)
        })
        .collect();
    let old = |sheet| Sheet {
        edited: -4_000,
        ..sheet
    };
    sheets.push(old(with_text(
        5_000,
        "Unrelated",
        "we had some bread butter only",
    )));
    sheets.push(old(with_text(5_001, "Bread butterscotch pudding", "")));
    sheets.push(old(with_text(
        5_002,
        "Other",
        "bread with no more than a word butter",
    )));
    let index = index(&sheets, 3);
    assert_eq!(typed(&index, "\"butter only\""), [5_000]);
    assert_eq!(typed(&index, "bread butter -and "), [5_001, 5_000, 5_002]);
    // An unfinished word of a title, which others have in what may be another form.
    let text = "the bread buttersc";
    assert_eq!(typed(&index, text), [5_001]);
    let found = pages(&candidates(
        &view(&index),
        &asker(0),
        text,
        Stage::Respelled,
    ));
    assert_eq!((found[0], found.len()), (5_001, CANDIDATES * ROUNDS));
}

#[test]
fn words_side_by_side_count_before_the_cut() {
    let far = format!("bread {} butter", "or ".repeat(40));
    let mut sheets: Vec<Sheet> = (0..600)
        .map(|number| with_text(number, "Notes", &far))
        .collect();
    let near = format!("bread butter {}", "or ".repeat(40));
    sheets.push(with_text(900, "Notes", &near));
    assert_eq!(typed(&index(&sheets, 2), "butter bread")[0], 900);
}

#[test]
fn own_pages_are_there_for_the_commonest_word() {
    let sheets: Vec<Sheet> = (0..2_500)
        .map(|number| Sheet {
            author: number % 100,
            ..with_text(number, "Weekly notes", "notes")
        })
        .collect();
    let index = index(&sheets, 2);
    let visits = Some(Visits::new(20.0, Days::new(1.0)));
    let opened = OwnPage {
        visits,
        favourite: Favourite::No,
    };
    let marked = OwnPage {
        visits: None,
        favourite: Favourite::Yes,
    };
    let ana = Asker {
        user: UserId(id(42)),
        own: HashMap::from([(PageId(id(2_400)), opened), (PageId(id(2_300)), marked)]),
        ..asker(0)
    };
    for text in ["notes", "n", "weekly notes"] {
        let found = pages(&candidates(&view(&index), &ana, text, Stage::Typed));
        assert_eq!(found[0], 2_400, "{text}");
        // The favourite, and what she made herself.
        let next: BTreeSet<u32> = found[1..27].iter().copied().collect();
        let own = (0..2_500).filter(|number| *number == 2_300 || number % 100 == 42);
        assert_eq!(next, own.collect(), "{text}");
    }
}

#[test]
fn a_page_with_exactly_that_title_comes_before_the_query() {
    let mut sheets: Vec<Sheet> = (0..600)
        .map(|number| Sheet::new(number, &format!("Plan of plans {number}")))
        .collect();
    sheets.push(Sheet {
        names: vec!["The PLAN".to_owned()],
        ..Sheet::new(700, "Something")
    });
    sheets.push(Sheet::new(701, "Plan - of -plans"));
    let index = index(&sheets, 2);
    let titled = |text| pages(&candidates(&view(&index), &asker(0), text, Stage::Title));
    assert_eq!(titled("the plan"), [700]);
    assert_eq!(titled("plan of -plans"), [701]);
    assert_eq!(titled("plan of plans"), [701]);
    assert_eq!(titled("plan of"), [0; 0]);
    assert_eq!(titled("plan of plans 5"), [5]);
}

#[test]
fn a_name_also_means_what_that_person_made() {
    let sheets = [
        Sheet {
            author: 7,
            ..Sheet::new(1, "Weekly notes")
        },
        Sheet {
            author: 8,
            ..Sheet::new(2, "Weekly notes")
        },
        with_text(3, "Weekly notes", "with Tobin"),
    ];
    let index = index(&sheets, 1);
    let people = People::new([(UserId(id(7)), "Tobin Reed"), (UserId(id(8)), "Priya")]);
    let view = index.view(&lists([0]), people).unwrap();
    let found = |text| {
        let mut found = pages(&candidates(&view, &asker(0), text, Stage::Typed));
        found.sort_unstable();
        found
    };
    assert_eq!(found("weekly tobin"), [1, 3]);
    assert_eq!(found("reed week"), [1]);
    assert_eq!(found("weekly tob"), [1, 3]);
    // Two letters could be the beginning of anybody's name.
    assert_eq!(found("weekly re"), [0; 0]);
    // A name alone asks for pages about that person.
    assert_eq!(found("tobin"), [3]);
}

#[test]
fn a_respelled_word_is_named_where_it_is() {
    let index = index(
        &[
            with_text(1, "Lasagna", ""),
            with_text(2, "Dinner", "a lasagna"),
            with_text(3, "Oven", "hot"),
        ],
        1,
    );
    let found = candidates(&view(&index), &asker(0), "lasanga ", Stage::Respelled);
    let respelled = || {
        vec![Respelling {
            typed: "lasanga".to_owned(),
            word: "lasagna".to_owned(),
        }]
    };
    let found: HashMap<u32, _> = found
        .into_iter()
        .map(|found| (number(found.page), found.respelled))
        .collect();
    assert_eq!(found, HashMap::from([(1, respelled()), (2, respelled())]));
}

#[test]
fn pages_are_listed_by_date_without_a_gap() {
    let sheets: Vec<Sheet> = (0..40)
        .map(|number| Sheet {
            // Several of each day.
            edited: i64::from(number * 7 % 11),
            created: i64::from(number / 5),
            space: number % 2,
            ..with_text(
                number,
                "Notes",
                if number % 3 == 0 { "soup" } else { "salad" },
            )
        })
        .collect();
    let index = index(&sheets, 3);
    let view = view(&index);
    let asker = asker(20);
    let filters = Filters {
        spaces: vec![zettel_api::SpaceId(id(1))],
        ..Filters::default()
    };
    for order in [
        Order::EditedNewest,
        Order::EditedOldest,
        Order::CreatedNewest,
        Order::CreatedOldest,
    ] {
        let place = |sheet: &&Sheet| match order {
            Order::EditedNewest => (-sheet.edited, sheet.number),
            Order::EditedOldest => (sheet.edited, sheet.number),
            Order::CreatedNewest => (-sheet.created, sheet.number),
            Order::CreatedOldest => (sheet.created, sheet.number),
        };
        let mut expected: Vec<&Sheet> = sheets.iter().filter(|sheet| sheet.space == 1).collect();
        expected.sort_by_key(place);
        let listed = |after| view.by_date(&filters, &asker, order, after, 7).unwrap();
        assert_eq!(all(listed), numbers(&expected), "{order:?}");

        expected.retain(|sheet| sheet.number % 3 == 0);
        let mut search = view
            .search("soup", Typing::Finished, &filters, &asker)
            .unwrap();
        let step = loop {
            let step = search.next(0).unwrap().unwrap();
            if step.stage == Stage::Typed {
                break step;
            }
        };
        let listed = |after| search.find_by_date(&step, order, after, 7).unwrap();
        assert_eq!(all(listed), numbers(&expected), "{order:?}");
    }
}

fn numbers(sheets: &[&Sheet]) -> Vec<u32> {
    sheets.iter().map(|sheet| sheet.number).collect()
}

/// Everything, part by part.
fn all(listed: impl Fn(Option<Dated>) -> Vec<Dated>) -> Vec<u32> {
    let mut all: Vec<Dated> = Vec::new();
    loop {
        let next = listed(all.last().copied());
        if next.is_empty() {
            break;
        }
        assert!(next.len() <= 7);
        all.extend(next);
    }
    all.iter().map(|dated| number(dated.page)).collect()
}

#[test]
fn a_filter_that_names_nothing_visible_finds_nothing() {
    let sheets = [
        Sheet::new(1, "Notes"),
        Sheet {
            list: 5,
            space: 9,
            ..Sheet::new(2, "Notes")
        },
    ];
    let index = index(&sheets, 1);
    let view = view(&index);
    let found = |filters: Filters| view.by_date(&filters, &asker(0), Order::EditedNewest, None, 9);
    let count = |filters| found(filters).unwrap().len();
    assert_eq!(count(Filters::default()), 1);
    assert_eq!(
        count(Filters {
            look_in: LookIn::Titles,
            ..Filters::default()
        }),
        1
    );
    let spaces = |space| Filters {
        spaces: vec![zettel_api::SpaceId(id(space))],
        ..Filters::default()
    };
    assert_eq!(
        [count(spaces(0)), count(spaces(9)), count(spaces(3))],
        [1, 0, 0]
    );
    let among = |pages: &[u32]| Filters {
        among: Some(pages.iter().map(|page| PageId(id(*page))).collect()),
        ..Filters::default()
    };
    assert_eq!(
        [count(among(&[1, 2])), count(among(&[2])), count(among(&[]))],
        [1, 0, 0]
    );
    let edited = |days: std::ops::Range<i64>| Filters {
        edited: vec![day(days.start)..day(days.end)],
        ..Filters::default()
    };
    assert_eq!([count(edited(0..1)), count(edited(1..2))], [1, 0]);
}

/// "stornieren" is on no page, and nothing would be found if it had to be left out like any other word.
#[test]
fn a_word_that_no_page_has_is_not_asked_for() {
    let sheets = [
        with_text(1, "Flat", "the deposit is three rents"),
        with_text(2, "Garage", "the deposit and the parking space"),
        with_text(3, "Kitchen", "soup"),
    ];
    let index = index(&sheets, 1);
    let found = |text, stage| {
        let found = pages(&candidates(&view(&index), &asker(0), text, stage));
        BTreeSet::from_iter(found)
    };
    let text = "xylotrope quellbrook deposit ";
    assert_eq!(found(text, Stage::Typed), BTreeSet::new());
    assert_eq!(found(text, Stage::OneDropped), BTreeSet::from([1, 2]));
    // Of the words that are known, only one may be missing.
    let text = "deposit parking space quellbrook ";
    assert_eq!(found(text, Stage::OneDropped), BTreeSet::from([2]));
}

#[test]
fn a_word_inside_a_longer_one_is_found_in_texts_too() {
    let sheets = [
        with_text(1, "Emergency", "Der Hauptwasserhahn ist im Keller"),
        with_text(2, "Workshop", "Die Tischkreissäge ist neu"),
        with_text(3, "Kitchen", "Ein Hahn und Wasser"),
        Sheet {
            list: 1,
            ..with_text(4, "Secret", "Wasserhahnschlüssel und Wandkreissäge")
        },
    ];
    let index = index(&sheets, 2);
    let found = |text, stage| pages(&candidates(&view(&index), &asker(0), text, stage));
    assert_eq!(found("wasserhahn", Stage::Typed), [0; 0]);
    assert_eq!(found("wasserhahn", Stage::Inside), [1]);
    assert_eq!(found("kreisäge", Stage::Inside), [0; 0]);
    assert_eq!(found("kreisäge", Stage::Respelled), [2]);
}

/// "how to use the" is in the first text, and says nothing of what was asked for.
#[test]
fn a_run_of_common_words_is_no_wording() {
    let sheets = [
        with_text(
            1,
            "Kitchen",
            "A note on how to use the coffee machine is next to the printer",
        ),
        with_text(
            2,
            "Printer",
            "How to change the paper, and what use the red button has",
        ),
        with_text(3, "Office", "We use paper"),
        with_text(4, "Hall", "The use of the hall"),
    ];
    let index = index(&sheets, 1);
    assert_eq!(typed(&index, "how to use the printer ")[0], 2);
    assert_eq!(typed(&index, "how to use the coffee ")[0], 1);
}

#[test]
fn a_date_is_found_however_it_is_written() {
    let sheets = [
        with_text(1, "Party", "Oma wird am 21. Juni 80"),
        with_text(2, "Tax", "Abgabe bis 31.07.2025"),
        with_text(3, "Version", "Build 21.6 is out"),
        with_text(4, "Shot", "Impfung am 12.04.2024"),
    ];
    let index = index(&sheets, 1);
    let found = |text| BTreeSet::from_iter(typed(&index, text));
    assert_eq!(found("21.6."), BTreeSet::from([1, 3]));
    assert_eq!(found("21.6"), BTreeSet::from([3]));
    assert_eq!(found("31.7."), BTreeSet::from([2]));
    assert_eq!(found("12. april"), BTreeSet::from([4]));
}

#[test]
fn any_known_word_is_enough_in_the_end() {
    let sheets = [
        with_text(1, "Bees", "Jonas has a hat with a net"),
        with_text(2, "Doctor", "The tetanusimpfung is due"),
        with_text(3, "Friends", "Jonas and Olga and the others"),
        with_text(4, "Friends", "Jonas calls"),
        with_text(5, "Boats", "one was sold"),
    ];
    let index = index(&sheets, 2);
    let text = "hat eine xylotrope tetanusimpfung quellbrook ";
    let found = pages(&candidates(&view(&index), &asker(0), text, Stage::Rarest));
    assert_eq!(BTreeSet::from_iter(found), BTreeSet::from([1, 2]));
}

#[test]
fn a_date_is_not_found_in_another_one() {
    let sheets = [
        with_text(1, "Fifth", "on 5 November"),
        with_text(2, "Eleventh", "on 2022-05-11"),
        with_text(3, "Eleventh", "on 11.05.2022"),
        with_text(4, "Fifth", "on 05.11.2023, at noon"),
        with_text(5, "Fifth", "2023-11-05"),
        with_text(6, "Eleventh", "until 11. Mai"),
        with_text(7, "Fifth", "from 5.11.23"),
    ];
    let index = index(&sheets, 2);
    let found = |text| BTreeSet::from_iter(typed(&index, text));
    for text in ["5 november ", "5.11.", "05.11. "] {
        assert_eq!(found(text), BTreeSet::from([1, 4, 5, 7]), "{text}");
    }
    for text in ["11 may ", "11. mai ", "11.5.", "11.05. "] {
        assert_eq!(found(text), BTreeSet::from([2, 3, 6]), "{text}");
    }
}

/// Whatever somebody pastes takes a moment and some memory, and no more.
#[test]
fn no_text_is_too_much() {
    let sheets: Vec<Sheet> = (0..300)
        .map(|number| {
            with_text(
                number,
                &format!("Notes {number}"),
                &format!("soup {number}x"),
            )
        })
        .collect();
    let index = index(&sheets, 2);
    let word = "x".repeat(200_000);
    let words: String = (0..20_000).map(|number| format!("wrod{number} ")).collect();
    for text in [
        word.clone(),
        word[..255].to_owned(),
        format!("notes {word}"),
        format!("\"{word} notes\" -{word}"),
        words.clone(),
        format!("\"{words}\""),
        "a-".repeat(50_000),
        "-\"a".repeat(50_000),
        "🎄".repeat(50_000),
        "東".repeat(50_000),
        "\u{301}\u{2}\u{1}\0~+".repeat(20_000),
    ] {
        let start: String = text.chars().take(12).collect();
        let before = std::time::Instant::now();
        let view = view(&index);
        let (filters, asker) = (Filters::default(), asker(0));
        let search = view.search(&text, Typing::InProgress, &filters, &asker);
        let mut search = search.unwrap();
        let mut steps = 0;
        while let Some(step) = search.next(0).unwrap() {
            assert!(step.terms.terms.len() <= 16, "{start}");
            search.find(&step).unwrap().next_candidates().unwrap();
            steps += 1;
        }
        assert!(steps <= 7, "{start}");
        println!("{start}: {:?}", before.elapsed());
    }
}

/// "holzhaus" may be `holz` and `haus`, on a page that has both. Where only one of them is, the page has
/// nothing of that word, so nothing of it stands near another word there either.
#[test]
fn half_of_a_split_word_stands_near_nothing() {
    // Each page that is found without one of the words, with what it has of the split one and how near.
    let dropped = |sheets: &[Sheet], text, split: usize| {
        let found = candidates(&view(&index(sheets, 1)), &asker(0), text, Stage::OneDropped);
        let of = |candidate: &Candidate| {
            let body = candidate.body.as_ref().unwrap();
            (number(candidate.page), body.per_term[split], body.nearness)
        };
        found.iter().map(of).collect::<Vec<_>>()
    };
    let titled = |number, title, word: &str| Sheet {
        blocks: vec![word.to_owned()],
        ..Sheet::new(number, title)
    };
    let nothing = |page| (page, Share::NONE, Share::NONE);

    // The half in a text, beside the title. A newer page without any of it still comes first.
    let older = Sheet {
        edited: -1,
        ..titled(0, "книга", "holz")
    };
    let sheets = [older, titled(1, "", "haus"), titled(2, "книга", "stein")];
    let found = dropped(&sheets, "книга holzhaus \"\"", 1);
    assert_eq!(found, [nothing(2), nothing(0)]);

    // The half in a title, beside the text.
    let sheets = [titled(0, "", "holz"), titled(1, "haus", "книга")];
    assert_eq!(dropped(&sheets, "holzhaus книга", 0), [nothing(1)]);
}
