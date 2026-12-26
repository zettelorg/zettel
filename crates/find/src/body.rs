//! How well the text of a page answers a query.

use crate::constants::{BODY_REPEATED, BODY_SATURATION, BODY_THERE};
use crate::share::{Share, real};
use crate::terms::Terms;

/// A place in a text where a term is answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Seen {
    /// Which word of the text it is.
    pub at: u32,
    /// Its place in [`Terms::terms`].
    pub term: usize,
}

/// How strong something is in a text that has it so many times, if it is worth `credit`.
#[must_use]
pub fn strength(times: usize, credit: Share) -> Share {
    if times == 0 {
        return Share::NONE;
    }
    let times = real(times);
    let repeated = BODY_REPEATED * times / (times + BODY_SATURATION);
    Share::new(BODY_THERE + repeated).times(credit)
}

/// How near the terms stand to each other: the number of different ones that a text has, over the length
/// of the shortest stretch with all of them. Nothing if it has only one.
///
/// Optional terms count if that is better. A page must not lose by having one of them somewhere else.
#[must_use]
pub fn nearness(mut seen: Vec<Seen>, terms: &Terms) -> Share {
    seen.sort_unstable();
    let all = shortest(&seen, terms.terms.len());
    seen.retain(|seen| {
        let term = terms.terms.get(seen.term);
        term.is_some_and(|term| term.is_required())
    });
    all.max(shortest(&seen, terms.terms.len()))
}

/// The same for places in order, of `terms` different terms at most.
fn shortest(seen: &[Seen], terms: usize) -> Share {
    let kinds = (0..terms).filter(|term| seen.iter().any(|seen| seen.term == *term));
    let kinds = kinds.count();
    if kinds < 2 {
        return Share::NONE;
    }
    let mut best = Share::NONE;
    let mut inside = vec![0_usize; terms];
    let mut start = seen.iter();
    for end in seen {
        count(&mut inside, end.term, |count| count + 1);
        // Leave out from the front what the rest does not need.
        while inside.iter().filter(|count| **count > 0).count() == kinds
            && let Some(first) = start.next()
        {
            let length = usize::try_from(end.at - first.at).unwrap_or(usize::MAX);
            best = best.max(Share::of(kinds, length.saturating_add(1)));
            count(&mut inside, first.term, |count| count.saturating_sub(1));
        }
    }
    best
}

fn count(inside: &mut [usize], term: usize, change: impl Fn(usize) -> usize) {
    if let Some(count) = inside.get_mut(term) {
        *count = change(*count);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Words, typing};

    fn near(places: &[(u32, usize)]) -> f64 {
        let terms = typing("lamp from oil", &Words::new(100, &[]));
        let seen = places.iter().map(|(at, term)| Seen {
            at: *at,
            term: *term,
        });
        nearness(seen.collect(), &terms).get()
    }

    #[test]
    fn terms_side_by_side_are_as_near_as_can_be() {
        assert_eq!(near(&[(7, 0), (8, 2)]), 1.0);
        assert_eq!(near(&[(8, 0), (7, 2)]), 1.0);
        // Two terms can be answered by one word.
        assert_eq!(near(&[(7, 0), (7, 2)]), 1.0);
        assert_eq!(near(&[(1, 0), (10, 2)]), 0.2);
        assert_eq!(near(&[(1, 0), (9, 2), (30, 0), (33, 2), (50, 2)]), 0.5);
    }

    #[test]
    fn one_term_is_near_nothing() {
        assert_eq!(near(&[]), 0.0);
        assert_eq!(near(&[(1, 0), (2, 0)]), 0.0);
    }

    #[test]
    fn an_optional_term_does_no_harm() {
        assert_eq!(near(&[(1, 0), (2, 2), (90, 1)]), 1.0);
        assert_eq!(near(&[(1, 0), (2, 1), (3, 2)]), 1.0);
        assert_eq!(near(&[(1, 0), (3, 2)]), 2.0 / 3.0);
    }

    #[test]
    fn repeating_a_word_helps_less_each_time() {
        let of = |times| strength(times, Share::ALL).get();
        assert_eq!(of(0), 0.0);
        assert!(of(1) > 0.3 && of(2) > of(1) && of(2) - of(1) > of(3) - of(2));
        assert!(of(1_000_000) < 0.5);
        assert_eq!(strength(1, Share::new(0.5)).get(), of(1) / 2.0);
    }
}
