//! What holds for the order of any pages, whatever the numbers in [`crate::constants`] are.

use proptest::prelude::*;
use zettel_text::title_words;

use crate::body::{Times, strength};
use crate::evidence::{Evidence, Proof};
use crate::index::{TitleIndex, TitleRow};
use crate::score::{Authorship, BodyMatch, Days, Favourite, Score, Standing, Whole};
use crate::share::Share;
use crate::stage::Stage;
use crate::steps::{Judged, Step, Steps};
use crate::terms::Typing;
use crate::termset::TermSet;
use crate::testing::Words;
use crate::title::Title;

const STANDING: Standing = Standing {
    age: Days::new(9.0),
    visits: None,
    favourite: Favourite::No,
    author: Authorship::Unknown,
    depth: 0,
};

/// A page as an index sees it: its title, and for each word of the query how often it is where.
#[derive(Debug, Clone)]
struct Page {
    title: String,
    text: Vec<Option<(Evidence, Times)>>,
    nearness: f64,
    words: u32,
    above: TermSet,
}

/// The last step for a query of three words, which looks at every page that has any of them.
fn step(words: &Words) -> Step {
    let mut steps = Steps::new("amber birch cedar", Typing::Finished, words);
    let mut all = std::iter::from_fn(|| steps.next(0, words));
    all.find(|step| step.stage == Stage::SomeMissing)
        .expect("that step")
}

fn vocabulary([amber, birch, cedar]: [u32; 3]) -> Words {
    Words::new(
        1_000,
        &[("amber", amber), ("birch", birch), ("cedar", cedar)],
    )
}

fn judge(step: &Step, page: &Page) -> Option<Judged> {
    let words = title_words(&page.title);
    let texts: Vec<_> = words.words.iter().map(|word| word.text()).collect();
    let title = Title {
        words: &texts,
        joined: &[],
        accented: &[],
    };
    let proof = |text: &Option<(Evidence, Times)>| {
        let (evidence, times) = (*text)?;
        strength(times, Proof::new(evidence, Share::ALL))
    };
    let mut passage = TermSet::NONE;
    for (at, text) in page.text.iter().enumerate() {
        if text.is_some() {
            passage.insert(at);
        }
    }
    let body = BodyMatch {
        per_term: page.text.iter().map(proof).collect(),
        nearness: Share::new(page.nearness),
        verbatim: Share::NONE,
        words: page.words,
        passage,
    };
    step.judge("", title, (Some(&body), page.above), STANDING)
}

fn score(step: &Step, page: &Page) -> Option<Score> {
    judge(step, page).map(|judged| judged.score)
}

fn evidence() -> impl Strategy<Value = Evidence> {
    prop::sample::select(vec![
        Evidence::Whole,
        Evidence::Form,
        Evidence::Begun,
        Evidence::Alike,
        Evidence::Beginning,
        Evidence::Respelled,
        Evidence::Inside,
        Evidence::Initials,
        Evidence::Similar,
    ])
}

fn times() -> impl Strategy<Value = Times> {
    (1_u32..9, 0_u32..2, 0_u32..2).prop_map(|(all, headings, tags)| Times {
        all,
        headings,
        tags,
        comments: 0,
    })
}

fn page() -> impl Strategy<Value = Page> {
    let word = prop::sample::select(vec![
        "amber",
        "birch",
        "cedar",
        "plan",
        "ambers",
        "cedarwood",
    ]);
    let title = prop::collection::vec(word, 0..4).prop_map(|words| words.join(" "));
    let text = prop::collection::vec(prop::option::of((evidence(), times())), 3);
    let above = prop::sample::subsequence(vec![0_usize, 1, 2], 0..=3);
    (title, text, 0.0..1.0_f64, 0_u32..90, above).prop_map(
        |(title, text, nearness, words, above)| {
            let mut set = TermSet::NONE;
            above.into_iter().for_each(|term| set.insert(term));
            Page {
                title,
                text,
                nearness,
                words,
                above: set,
            }
        },
    )
}

/// A word, and something that is only like it: longer, or with a letter that is another one.
fn like(word: &str) -> impl Strategy<Value = String> {
    let word = word.to_owned();
    (0_usize..4, "[a-z]{1,3}").prop_map(move |(kind, more)| match kind {
        0 => format!("{word}{more}"),
        1 => format!("{more}{word}"),
        2 => format!("{more}{word}{more}"),
        _ => word.replacen(['m', 'i', 'd'], "x", 1),
    })
}

proptest! {
    /// In a title, whatever stands beside it.
    #[test]
    fn a_title_with_the_word_comes_before_one_with_something_like_it(
        other in like("amber"),
        before in prop::sample::select(vec!["", "plan ", "the old "]),
        after in prop::sample::select(vec!["", " plan", " of 2026"]),
        typed in prop::sample::select(vec!["amber", "amber ", "amber plan"]),
    ) {
        prop_assume!(other != "amber");
        let titles = [&other, "amber"].map(|word| format!("{before}{word}{after}"));
        let mut index = TitleIndex::default();
        index.replace((0..).zip(&titles).map(|(number, title)| TitleRow {
            number,
            title: title.clone(),
            names: Vec::new(),
            age: Days::new(9.0),
            above: None,
        }));
        let found: Vec<u32> = index.search(typed).iter().map(|hit| hit.number).collect();
        prop_assert_eq!(found.first(), Some(&1), "{:?} for {:?}", titles, typed);
    }

    /// In a text, where the page has it as often and in the same places.
    #[test]
    fn a_text_with_better_evidence_never_comes_after_one_with_less(
        page in page(),
        at in 0_usize..3,
        two in (evidence(), evidence()),
        times in times(),
        pages in prop::array::uniform3(1_u32..900),
    ) {
        let words = vocabulary(pages);
        let step = step(&words);
        let with = |evidence| {
            let mut page = page.clone();
            page.text[at] = Some((evidence, times));
            score(&step, &page)
        };
        let (better, less) = (two.0.min(two.1), two.0.max(two.1));
        prop_assert!(with(better) >= with(less), "{better:?} {less:?}");
    }

    #[test]
    fn one_more_word_never_lowers_a_page(
        page in page(),
        at in 0_usize..3,
        more in (evidence(), times()),
        pages in prop::array::uniform3(1_u32..900),
    ) {
        let words = vocabulary(pages);
        let step = step(&words);
        let before = score(&step, &page);
        let mut with = page.clone();
        with.text[at] = match page.text[at] {
            None => Some(more),
            Some((evidence, times)) => Some((evidence, Times { all: times.all + 1, ..times })),
        };
        prop_assert!(score(&step, &with) >= before);
        // Nor does a page above it that has one.
        let mut below = page.clone();
        below.above.insert(at);
        prop_assert!(score(&step, &below) >= before);
    }

    #[test]
    fn a_page_that_lacks_a_word_never_comes_before_one_that_has_all(
        one in page(),
        other in page(),
        pages in prop::array::uniform3(1_u32..900),
    ) {
        let words = vocabulary(pages);
        let step = step(&words);
        if let (Some(one), Some(other)) = (judge(&step, &one), judge(&step, &other)) {
            let lacks = |judged: Judged| judged.whole == Whole::WordMissing;
            if lacks(one) && other.whole == Whole::AsTyped {
                prop_assert!(one.score < other.score, "{one:?} {other:?}");
            }
        }
    }
}
