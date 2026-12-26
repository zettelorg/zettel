use proptest::prelude::*;
use zettel_text::Need;

use super::*;
use crate::body::strength;
use crate::quality::Likeness;
use crate::terms::Typing;
use crate::terms::{Rarity, Reading, Term};
use crate::wording::Wording;

fn terms(pages: &[u32]) -> Terms {
    let term = |pages: &u32| Term {
        typed: None,
        alternatives: Vec::new(),
        need: Need::Required,
        pages: *pages,
        rarity: Rarity::new(*pages, 1_000),
    };
    Terms {
        terms: pages.iter().map(term).collect(),
        excluded: Vec::new(),
        reading: Reading::AsTyped,
        likeness: Likeness::Guessed,
    }
}

const PLAIN: Standing = Standing {
    age: Days::new(1e6),
    visits: None,
    favourite: Favourite::No,
    author: Authorship::Unknown,
    depth: 0,
};

fn shares(values: &[f64]) -> Vec<Share> {
    values.iter().map(|value| Share::new(*value)).collect()
}

fn page(per_term: &[f64], coverage: f64) -> Signals {
    Signals {
        title: TitleMatch {
            per_term: shares(per_term),
            coverage: Share::new(coverage),
            order: Share::NONE,
        },
        body: None,
        standing: PLAIN,
        whole: Whole::AsTyped,
    }
}

fn points(signals: &Signals, pages: &[u32]) -> f64 {
    (score(signals, &terms(pages)).get() * 100.0).round() / 100.0
}

#[test]
fn a_title_is_worth_what_the_formula_says() {
    assert_eq!(points(&page(&[1.0], 1.0), &[1]), 5.8);
    assert_eq!(points(&page(&[0.5], 1.0), &[1]), 3.4);
    let respelled = Signals {
        whole: Whole::Respelled,
        ..page(&[1.0], 0.0)
    };
    assert_eq!(points(&respelled, &[1]), 4.5);
}

#[test]
fn a_text_counts_less_the_longer_it_is() {
    let body = |words| Signals {
        body: Some(BodyMatch {
            per_term: shares(&[0.5]),
            nearness: Share::ALL,
            verbatim: Share::NONE,
            words,
        }),
        ..page(&[0.0], 0.0)
    };
    assert_eq!(points(&body(0), &[1]), 2.8);
    assert_eq!(points(&body(240), &[1]), 2.65);
    assert!(points(&body(24_000), &[1]) < 2.4);
}

#[test]
fn three_words_as_typed_do_as_much_as_a_title() {
    let wording = |words| {
        let text = Wording::new("one of them was there", Typing::Finished, &terms(&[1]))
            .expect("five words");
        Signals {
            body: Some(BodyMatch {
                per_term: shares(&[0.0]),
                nearness: Share::NONE,
                verbatim: text.share(0..words),
                words: 0,
            }),
            ..page(&[0.0], 0.0)
        }
    };
    let whole = points(&page(&[0.0], 0.0), &[1]);
    // The page has the only term, or nothing would count.
    let has = |words| {
        let mut signals = wording(words);
        signals.title.per_term = shares(&[1.0]);
        points(&signals, &[1]) - whole
    };
    assert_eq!([has(2), has(3), has(5)], [4.0, 8.0, 12.0]);
}

#[test]
fn missing_a_rare_word_costs_more_than_missing_a_common_one() {
    let has_rare = points(&page(&[1.0, 0.0], 1.0), &[1, 500]);
    let has_common = points(&page(&[0.0, 1.0], 1.0), &[1, 500]);
    assert!(
        has_rare > 3.0 && has_common < 2.0,
        "{has_rare} {has_common}"
    );
}

#[test]
fn standing_is_the_persons_own() {
    let worth = |standing: Standing| (standing.worth() * 1_000.0).round() / 1_000.0;
    let visits = |score, days| Some(Visits::new(score, Days::new(days)));
    for (standing, expected) in [
        (PLAIN, 0.0),
        (
            Standing {
                age: Days::new(0.0),
                ..PLAIN
            },
            0.2,
        ),
        (
            Standing {
                age: Days::new(120.0),
                ..PLAIN
            },
            0.1,
        ),
        (
            Standing {
                visits: visits(31.0, 0.0),
                ..PLAIN
            },
            0.6,
        ),
        (
            Standing {
                visits: visits(1e9, 30.0),
                ..PLAIN
            },
            0.3,
        ),
        (
            Standing {
                visits: visits(1.0, 0.0),
                ..PLAIN
            },
            0.12,
        ),
        (
            Standing {
                favourite: Favourite::Yes,
                ..PLAIN
            },
            0.2,
        ),
        (
            Standing {
                author: Authorship::Own,
                ..PLAIN
            },
            0.2,
        ),
        (Standing { depth: 3, ..PLAIN }, -0.06),
        (
            Standing {
                depth: 200,
                ..PLAIN
            },
            -0.12,
        ),
    ] {
        assert_eq!(worth(standing), expected, "{standing:?}");
    }
}

#[test]
fn a_score_of_now_is_the_same_as_one_of_the_last_visit() {
    let since = Days::new(45.0);
    // 7 · 0.5^1.5
    let [then, now] = [Visits::new(7.0, since), Visits::as_of_now(2_475, since)];
    assert!((then.weight() - now.weight()).abs() < 1e-4);
    // Long ago is no reason for a number that is not one.
    let ancient = Visits::as_of_now(0, Days::new(1e9));
    assert_eq!(ancient.weight(), 0.0);
}

#[test]
fn differences_in_the_last_digits_are_none() {
    // What a browser and a server make of the same logarithm.
    let [here, there] = [5.123_456_789_012, 5.123_456_789_013].map(Score::new);
    assert_eq!(here, there);
    assert!(Score::new(5.123_457) > here);
}

#[test]
fn nothing_comes_before_the_title_itself() {
    let title = |whole, standing| Signals {
        whole,
        standing,
        ..page(&[1.0], 1.0)
    };
    let loved = Standing {
        age: Days::new(0.0),
        visits: Some(Visits::new(1e9, Days::new(0.0))),
        favourite: Favourite::Yes,
        author: Authorship::Own,
        depth: 0,
    };
    let deep = Standing { depth: 9, ..PLAIN };
    let query = Signals {
        body: Some(BodyMatch {
            per_term: vec![strength(usize::MAX, Share::ALL)],
            nearness: Share::ALL,
            verbatim: Share::ALL,
            words: 0,
        }),
        ..title(Whole::AsTyped, loved)
    };
    assert!(points(&title(Whole::Title, deep), &[1]) > points(&query, &[1]));
}

#[test]
fn an_optional_term_helps_a_little_and_its_lack_does_no_harm() {
    let mut two = terms(&[1, 1]);
    two.terms[1].need = Need::Optional;
    let of = |shares: &[f64], terms: &Terms| score(&page(shares, 0.5), terms);
    let [with, without] = [[1.0, 1.0], [1.0, 0.0]].map(|shares| of(&shares, &two));
    assert!(with > without && with.get() < without.get() * 1.25);
    assert_eq!(without, of(&[1.0], &terms(&[1])));
}

proptest! {
    #[test]
    fn a_better_answer_never_lowers_the_score(
        shares in prop::collection::vec((0.0..1.0_f64, 0_u32..1_000), 1..5),
        at in any::<prop::sample::Index>(),
        coverage in 0.0..1.0_f64,
    ) {
        let (mut per_term, pages): (Vec<_>, Vec<_>) = shares.into_iter().unzip();
        let before = score(&page(&per_term, coverage), &terms(&pages));
        let at = at.index(per_term.len());
        per_term[at] = (per_term[at] + 0.1).min(1.0);
        prop_assert!(score(&page(&per_term, coverage), &terms(&pages)) >= before);
    }
}
