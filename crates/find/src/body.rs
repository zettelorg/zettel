//! How well the text of a page answers a query.

use crate::constants::{
    BODY_REPEATED, BODY_SATURATION, BODY_THERE, IN_COMMENT, IN_HEADING, IN_TAG, SCATTERED,
};
use crate::evidence::Proof;
use crate::share::Share;
use crate::tally::Mean;
use crate::terms::Terms;
use crate::termset::TermSet;

/// A place in a text where a term is answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Seen {
    /// Which word of the text it is.
    pub at: u32,
    /// Its place in [`Terms::terms`].
    pub term: usize,
}

/// How often something is on a page, and where.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Times {
    /// Everywhere, also in what follows.
    pub all: u32,
    pub headings: u32,
    /// In the names of its tags.
    pub tags: u32,
    pub comments: u32,
}

/// How strong something is in a text that has it so many times, if it proves so much.
#[must_use]
pub fn strength(times: Times, proof: Proof) -> Option<Proof> {
    if times.all == 0 {
        return None;
    }
    let all = f64::from(times.all);
    let there = BODY_THERE + BODY_REPEATED * all / (all + BODY_SATURATION);
    let place = match times {
        Times { tags: 1.., .. } => IN_TAG,
        Times { headings: 1.., .. } => IN_HEADING,
        Times { all, comments, .. } if comments >= all => IN_COMMENT,
        Times { .. } => 1.0,
    };
    Some(proof.weakened(Share::new(there * place)))
}

/// How near the terms stand to each other: the best of all stretches, by how many different terms it has for its length,
/// and how many of all.
///
/// Optional terms count if that is better. A page must not lose by having one of them somewhere else, nor by any other
/// place of a term: one more place is only one more stretch to choose from.
#[must_use]
pub fn nearness(mut seen: Vec<Seen>, terms: &Terms) -> Share {
    seen.sort_unstable();
    let all = best_stretch(&seen, terms.terms.len());
    seen.retain(|seen| {
        let term = terms.terms.get(seen.term);
        term.is_some_and(|term| term.is_required())
    });
    all.max(best_stretch(&seen, terms.required().count()))
}

/// How long a text is, and what counts as one passage of it.
#[derive(Debug, Clone, Copy)]
pub struct Stretch {
    /// The length of the text, in words.
    pub words: u32,
    /// That of a passage: [`PASSAGE`](crate::constants::PASSAGE), or more if more was typed.
    pub together: u32,
    /// The terms that are about all of it, wherever they stand: the name of a tag.
    pub everywhere: TermSet,
}

/// The terms that one passage of a text has, of all passages the one whose terms say most. Two words that are pages apart are
/// hardly about one thing. `seen` has the places of the terms.
#[must_use]
pub fn passage(mut seen: Vec<Seen>, of: Stretch, terms: &Terms) -> TermSet {
    let weight = |set: TermSet| weight_of(set, terms);
    let set = |seen: &[Seen]| {
        let mut set = of.everywhere;
        seen.iter().for_each(|seen| set.insert(seen.term));
        set
    };
    if of.words <= of.together {
        return set(&seen);
    }
    seen.sort_unstable();
    let mut best = of.everywhere;
    let mut start = 0;
    for (end, last) in seen.iter().enumerate() {
        while seen
            .get(start)
            .is_some_and(|first| last.at - first.at >= of.together)
        {
            start += 1;
        }
        let here = seen.get(start..=end).map_or(of.everywhere, set);
        if weight(here) > weight(best) {
            best = here;
        }
    }
    best
}

/// How much of a query a page has, by rarity. `firm` are the terms that its title, a title above it, or one passage of its
/// text has, and `loose` those that are anywhere in a long text. `worth` says how much it is to have one: less than 1 if
/// something else is only taken for it.
#[must_use]
pub fn presence(
    firm: TermSet,
    loose: TermSet,
    terms: &Terms,
    worth: impl Fn(usize) -> f64,
) -> Share {
    let mut all = Mean::default();
    for (at, term) in terms.terms.iter().enumerate() {
        if firm.has(at) {
            all.add(worth(at), term);
        } else if loose.has(at) {
            all.add(SCATTERED * worth(at), term);
        }
    }
    all.of_required(terms)
}

fn weight_of(set: TermSet, terms: &Terms) -> f64 {
    let terms = terms.terms.iter().enumerate();
    let there = terms.filter(|(at, term)| set.has(*at) && term.is_required());
    there.map(|(_, term)| term.rarity.get()).sum()
}

fn kinds(seen: &[Seen]) -> usize {
    let mut terms: Vec<usize> = seen.iter().map(|seen| seen.term).collect();
    terms.sort_unstable();
    terms.dedup();
    terms.len()
}

/// The same for places in order, where `terms` different terms could be.
fn best_stretch(seen: &[Seen], terms: usize) -> Share {
    let worth = |has: usize| {
        let length = shortest(seen, has)?;
        let length = usize::try_from(length).unwrap_or(usize::MAX);
        Some(Share::of(has, length).times(Share::of(has - 1, terms.saturating_sub(1))))
    };
    let worth = (2..=kinds(seen)).filter_map(worth);
    worth.fold(Share::NONE, Share::max)
}

/// The length of the shortest stretch with at least `wanted` different terms, for places in order.
fn shortest(seen: &[Seen], wanted: usize) -> Option<u32> {
    let mut best: Option<u32> = None;
    let mut inside: Vec<(usize, usize)> = Vec::new();
    let mut start = seen.iter();
    for end in seen {
        match inside.iter_mut().find(|(term, _)| *term == end.term) {
            Some((_, count)) => *count += 1,
            None => inside.push((end.term, 1)),
        }
        // Leave out from the front what the rest does not need.
        while inside.len() >= wanted
            && let Some(first) = start.next()
        {
            let length = (end.at - first.at).saturating_add(1);
            best = Some(best.map_or(length, |best| best.min(length)));
            leave(&mut inside, first.term);
        }
    }
    best
}

fn leave(inside: &mut Vec<(usize, usize)>, term: usize) {
    let at = inside.iter().position(|(other, _)| *other == term);
    if let Some((_, count)) = at.and_then(|at| inside.get_mut(at)) {
        *count -= 1;
    }
    inside.retain(|(_, count)| *count > 0);
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::constants::PASSAGE;
    use crate::testing::{Words, typing};

    fn stretch(words: u32) -> Stretch {
        Stretch {
            words,
            together: PASSAGE,
            everywhere: TermSet::NONE,
        }
    }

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

    fn times(all: u32) -> Times {
        Times {
            all,
            ..Times::default()
        }
    }

    fn strong(times: Times) -> f64 {
        strength(times, Proof::FULL).map_or(0.0, |proof| proof.share().get())
    }

    #[test]
    fn repeating_a_word_helps_less_each_time() {
        let of = |all| strong(times(all));
        assert_eq!(of(0), 0.0);
        assert!(of(1) > BODY_THERE && of(2) > of(1) && of(2) - of(1) > of(3) - of(2));
        assert!(of(1_000_000) <= BODY_THERE + BODY_REPEATED);
        let form = Proof::new(crate::Evidence::Form, Share::ALL);
        let form = strength(times(1), form).map_or(0.0, |proof| proof.share().get());
        assert!(form < of(1));
    }

    #[test]
    fn where_a_word_is_says_how_much_a_page_is_about_it() {
        let text = strong(times(2));
        let heading = strong(Times {
            headings: 1,
            ..times(2)
        });
        let tag = strong(Times {
            tags: 1,
            ..times(2)
        });
        let comment = strong(Times {
            comments: 2,
            ..times(2)
        });
        assert!(tag > heading && heading > text && text > comment && comment > 0.0);
        // One of the two is in the text itself.
        assert_eq!(
            strong(Times {
                comments: 1,
                ..times(2)
            }),
            text
        );
    }

    #[test]
    fn words_that_are_pages_apart_are_not_together() {
        let seen = |places: &[(u32, usize)]| -> Vec<Seen> {
            places
                .iter()
                .map(|(at, term)| Seen {
                    at: *at,
                    term: *term,
                })
                .collect()
        };
        let terms = typing("oil lamp ", &Words::new(100, &[("oil", 1), ("lamp", 1)]));
        let count =
            |places: &[(u32, usize)], words| passage(seen(places), stretch(words), &terms).len();
        let far = [(1, 0), (PASSAGE + 9, 1)];
        assert_eq!(count(&far, PASSAGE * 3), 1);
        assert_eq!(count(&far, PASSAGE), 2, "all of the text is one passage");
        assert_eq!(
            count(&[(1, 0), (PASSAGE + 9, 1), (PASSAGE + 11, 0)], PASSAGE * 3),
            2
        );
        // A tag stands at the top, and belongs to the last line as well.
        let mut everywhere = TermSet::NONE;
        everywhere.insert(1);
        let tagged = Stretch {
            everywhere,
            ..stretch(PASSAGE * 3)
        };
        assert_eq!(passage(seen(&far), tagged, &terms).len(), 2);
    }

    proptest! {
        /// Whatever else a text has: no other place of a word makes the words of a query stand less near.
        #[test]
        fn one_more_place_never_does_harm(
            places in prop::collection::vec((0_u32..60, 0_usize..3), 0..12),
            more in (0_u32..60, 0_usize..3),
            words in 0_u32..1_000,
        ) {
            let before = near(&places);
            let seen = |places: &[(u32, usize)]| -> Vec<Seen> {
                places.iter().map(|(at, term)| Seen { at: *at * 10, term: *term }).collect()
            };
            let terms = typing("lamp from oil", &Words::new(100, &[]));
            let weight = |places: &[(u32, usize)]| {
                weight_of(passage(seen(places), stretch(words), &terms), &terms)
            };
            let (weight_before, mut places) = (weight(&places), places.clone());
            places.push(more);
            prop_assert!(near(&places) >= before);
            prop_assert!(weight(&places) >= weight_before);
        }
    }
}
