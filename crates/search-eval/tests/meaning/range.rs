//! What is shown for sure, and what may be shown: the numbers of a model are not the same to the last digit on every processor.

use std::ops::Not;

use zettel_api::SearchResponse;
use zettel_meaning::ruler;

use super::searches::{Mark, Marks, best, worse};

/// How far the nearness of a page can be from what another processor says.
///
/// It was measured and not chosen: 90,916 cosines, of 119 of these queries with each of the 764 pages (one is
/// too short to be compared), on one machine, with parts of its instruction set switched off in copies of `rten-simd` and `rten-gemm` 0.28.0. The same with more threads and without VNNI,
/// at most 0.00026 apart without AVX-512, which is what some machines of GitHub have, and no further with neither that nor AVX2.
/// This is four times the largest, for processors that nobody has tried. Measure again for another version of the runtime or another model.
pub(super) const DRIFT: f32 = 0.001;

/// A page that is near, or nearly so.
#[derive(Debug, Clone, Copy)]
pub(super) struct Near {
    pub(super) cosine: f32,
    pub(super) is_wanted: bool,
}

/// Whether something is so: on every processor, and on any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Range {
    pub(super) surely: bool,
    pub(super) perhaps: bool,
}

impl Range {
    pub(super) const YES: Self = Self {
        surely: true,
        perhaps: true,
    };
    pub(super) const NO: Self = Self {
        surely: false,
        perhaps: false,
    };
}

impl Not for Range {
    type Output = Self;

    fn not(self) -> Self {
        Self {
            surely: !self.perhaps,
            perhaps: !self.surely,
        }
    }
}

pub(super) fn is_any_shown(near: &[Near]) -> Range {
    let is_any = |least: f32| near.iter().any(|it| it.cosine >= least);
    Range {
        surely: is_any(ruler::BUILT_IN + DRIFT),
        perhaps: is_any(ruler::BUILT_IN - DRIFT),
    }
}

/// Whether a wanted page is among the few that are shown.
pub(super) fn is_wanted_shown(near: &[Near]) -> Range {
    // Two pages can change their places if both are off.
    let before = |cosine: f32| near.iter().filter(|it| it.cosine > cosine).count();
    let wanted = || near.iter().filter(|it| it.is_wanted).map(|it| it.cosine);
    let surely = wanted().any(|cosine| {
        // It is among these itself.
        cosine >= ruler::BUILT_IN + DRIFT
            && before(cosine - 2.0 * DRIFT) <= SearchResponse::MAX_SIMILAR
    });
    let perhaps = wanted().any(|cosine| {
        cosine >= ruler::BUILT_IN - DRIFT
            && before(cosine + 2.0 * DRIFT) < SearchResponse::MAX_SIMILAR
    });
    Range { surely, perhaps }
}

const PERHAPS: Range = Range {
    surely: false,
    perhaps: true,
};

fn near(cosine: f32) -> Near {
    Near {
        cosine,
        is_wanted: false,
    }
}

fn wanted(cosine: f32) -> Near {
    Near {
        cosine,
        is_wanted: true,
    }
}

#[test]
fn what_is_close_to_the_threshold_is_for_neither_side() {
    for (off, range) in [
        (0.003, Range::YES),
        (0.0005, PERHAPS),
        (-0.0005, PERHAPS),
        (-0.003, Range::NO),
    ] {
        let page = wanted(ruler::BUILT_IN + off);
        assert_eq!(is_any_shown(&[page]), range, "{off}");
        assert_eq!(is_wanted_shown(&[near(0.9), page]), range, "{off}");
    }
    assert_eq!(!Range::YES, Range::NO);
    assert_eq!(!PERHAPS, PERHAPS);
    assert_eq!(is_any_shown(&[]), Range::NO);
    assert_eq!(is_wanted_shown(&[near(0.9)]), Range::NO);
}

#[test]
fn so_is_what_is_close_to_the_last_place() {
    let four = [near(0.9), near(0.8), near(0.7), near(0.6)];
    for (fifth, range) in [
        (0.45, Range::YES),
        (0.499, PERHAPS),
        (0.501, PERHAPS),
        (0.55, Range::NO),
    ] {
        let mut pages = four.to_vec();
        pages.extend([near(fifth), wanted(0.5)]);
        assert_eq!(is_wanted_shown(&pages), range, "{fifth}");
    }
}

/// Every number here can be that of the same search on two machines, or not.
#[test]
fn only_a_clear_change_is_one() {
    let mark = |surely, at_most| Mark {
        queries: 25,
        by_words: 0,
        surely,
        at_most,
    };
    for (now, is_worse, is_better) in [
        ((14, 16), false, false),
        ((13, 14), false, false),
        ((13, 13), true, false),
        ((16, 18), false, false),
        ((17, 17), false, true),
    ] {
        let (now, before) = (mark(now.0, now.1), mark(14, 16));
        assert_eq!(now.is_worse_than(&before), is_worse, "{now:?}");
        assert_eq!(before.or_better(&now) != before, is_better, "{now:?}");
    }
    let fewer_words = Mark {
        by_words: 1,
        ..mark(14, 16)
    };
    assert!(mark(14, 16).is_worse_than(&fewer_words));
}

/// One kind, with its queries, what words find of them, and the range.
fn marks([queries, by_words, surely, at_most]: [u32; 4]) -> Marks {
    let mark = Mark {
        queries,
        by_words,
        surely,
        at_most,
    };
    Marks::from([("question".to_owned(), mark)])
}

#[test]
fn a_kind_is_worse_with_the_same_queries_or_when_it_is_gone() {
    let before = marks([50, 50, 50, 50]);
    let is_worse = |now: &Marks| worse(now, &before) == ["question"];
    assert!(is_worse(&marks([50, 49, 50, 50])));
    assert!(is_worse(&marks([50, 50, 48, 49])));
    assert!(is_worse(&Marks::new()));
    assert!(!is_worse(&marks([50, 50, 49, 50])));
    // All of fewer queries: that is to be written down, and no reason to stop before.
    assert!(!is_worse(&marks([45, 45, 45, 45])));
}

#[test]
fn what_is_written_down_gets_lower_in_nothing() {
    let before = [25, 1, 14, 16];
    for (now, written) in [
        // More by words, and a range that is lower, wider or higher, and nearly the same.
        ([25, 2, 13, 15], [25, 2, 14, 16]),
        ([25, 2, 13, 18], [25, 2, 14, 16]),
        ([25, 2, 15, 17], [25, 2, 14, 16]),
        // More for sure than was possible, and fewer by words.
        ([25, 0, 17, 18], [25, 1, 17, 18]),
        ([25, 2, 17, 17], [25, 2, 17, 17]),
        ([25, 0, 13, 13], before),
        // Other queries are another measure.
        ([20, 0, 9, 9], [20, 0, 9, 9]),
    ] {
        let found = best(&marks(now), &marks(before));
        assert_eq!(found, marks(written), "{now:?}");
    }
    assert_eq!(best(&marks(before), &Marks::new()), marks(before));
}
