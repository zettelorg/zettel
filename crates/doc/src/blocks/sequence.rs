//! What two lists have in common.

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;
use std::ops::Range;

/// The same thing, by its index in a list as it is and as it is wanted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Pair {
    pub(crate) have: usize,
    pub(crate) want: usize,
}

/// The most comparisons that are made to find the longest sequence.
const MAX_COMPARISONS: usize = 4_000_000;

/// The longest sequence of equal things that both lists have in the same order. In very long lists
/// that differ in many places it can be a little shorter.
pub(crate) fn common_sequence<T: Eq + Hash>(have: &[T], want: &[T]) -> Vec<Pair> {
    let shorter = have.len().min(want.len());
    let is_same = |(a, b): &(&T, &T)| a == b;
    let top = have.iter().zip(want).take_while(is_same).count();
    let from_bottom = have.iter().rev().zip(want.iter().rev());
    let bottom = from_bottom.take(shorter - top).take_while(is_same).count();

    let (have_end, want_end) = (have.len() - bottom, want.len() - bottom);
    let (have_middle, want_middle) = (&have[top..have_end], &want[top..want_end]);
    let middle = if have_middle.len().saturating_mul(want_middle.len()) <= MAX_COMPARISONS {
        longest_common(have_middle, want_middle)
    } else {
        first_common(have_middle, want_middle)
    };
    let pair = |have, want| Pair { have, want };
    let head = (0..top).map(|index| pair(index, index));
    let middle = middle
        .into_iter()
        .map(|found| pair(top + found.have, top + found.want));
    let tail = (0..bottom).map(|index| pair(have_end + index, want_end + index));
    head.chain(middle).chain(tail).collect()
}

fn longest_common<T: Eq>(have: &[T], want: &[T]) -> Vec<Pair> {
    best_pairs(have.len(), want.len(), |a, b| {
        (have[a] == want[b]).then_some(1)
    })
}

/// The pairs, in the same order on both sides, whose values come to the most. `value` is `None` for two
/// that cannot be a pair. The work and the memory grow with the product of both lengths.
pub(crate) fn best_pairs(
    have: usize,
    want: usize,
    value: impl Fn(usize, usize) -> Option<u32>,
) -> Vec<Pair> {
    // The most that can come of what is left of both from here on.
    let columns = want + 1;
    let mut best = vec![0_u32; (have + 1) * columns];
    for a in (0..have).rev() {
        for b in (0..want).rev() {
            let at = a * columns + b;
            let apart = best[at + columns].max(best[at + 1]);
            let paired = value(a, b).map_or(0, |value| value + best[at + columns + 1]);
            best[at] = apart.max(paired);
        }
    }
    let mut pairs = Vec::new();
    let (mut a, mut b) = (0, 0);
    while a < have && b < want {
        let at = a * columns + b;
        let paired = value(a, b).map(|value| value + best[at + columns + 1]);
        if paired == Some(best[at]) {
            pairs.push(Pair { have: a, want: b });
            (a, b) = (a + 1, b + 1);
        } else if best[at] == best[at + columns] {
            a += 1;
        } else {
            b += 1;
        }
    }
    pairs
}

/// What is between pairs in both lists, before the first and after the last one included.
pub(crate) fn between(
    pairs: &[Pair],
    have: usize,
    want: usize,
) -> Vec<(Range<usize>, Range<usize>)> {
    let mut gaps = Vec::with_capacity(pairs.len() + 1);
    let mut from = Pair { have: 0, want: 0 };
    for to in pairs.iter().copied().chain([Pair { have, want }]) {
        gaps.push((from.have..to.have, from.want..to.want));
        from = Pair {
            have: to.have + 1,
            want: to.want + 1,
        };
    }
    gaps
}

/// Each with the first equal one that is free, as far as those are in order.
fn first_common<T: Eq + Hash>(have: &[T], want: &[T]) -> Vec<Pair> {
    let mut places: HashMap<&T, VecDeque<usize>> = HashMap::new();
    for (place, thing) in have.iter().enumerate() {
        places.entry(thing).or_default().push_back(place);
    }
    let mut partner = |thing| places.get_mut(thing).and_then(VecDeque::pop_front);
    longest_rise(&want.iter().map(&mut partner).collect::<Vec<_>>())
}

/// The most pairs that are in the same order on both sides.
pub(super) fn longest_rise(partner: &[Option<usize>]) -> Vec<Pair> {
    let pairs: Vec<Pair> = partner
        .iter()
        .enumerate()
        .filter_map(|(want, have)| have.map(|have| Pair { have, want }))
        .collect();
    // For each length, the pair on which a rise of that length ends lowest.
    let mut ends: Vec<usize> = Vec::new();
    let mut before: Vec<Option<usize>> = Vec::with_capacity(pairs.len());
    for (index, pair) in pairs.iter().enumerate() {
        let length = ends.partition_point(|&end| pairs[end].have < pair.have);
        before.push(length.checked_sub(1).map(|shorter| ends[shorter]));
        match ends.get_mut(length) {
            Some(end) => *end = index,
            None => ends.push(index),
        }
    }
    let mut rise = Vec::with_capacity(ends.len());
    let mut next = ends.last().copied();
    while let Some(index) = next {
        rise.push(pairs[index]);
        next = before[index];
    }
    rise.reverse();
    rise
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rise(partner: &[Option<usize>]) -> Vec<(usize, usize)> {
        let rise = longest_rise(partner).into_iter();
        rise.map(|pair| (pair.have, pair.want)).collect()
    }

    #[test]
    fn the_longest_rise_moves_as_few_as_possible() {
        assert_eq!(rise(&[]), []);
        assert_eq!(rise(&[None, None]), []);
        // The last one moved to the top.
        assert_eq!(
            rise(&[Some(3), Some(0), None, Some(1), Some(2)]),
            [(0, 1), (1, 3), (2, 4)]
        );
        assert_eq!(rise(&[Some(2), Some(1), Some(0)]).len(), 1);
    }

    fn common(have: &str, want: &str) -> String {
        let (have, want) = (have.as_bytes(), want.as_bytes());
        let pairs = common_sequence(have, want);
        assert!(pairs.is_sorted_by(|a, b| a.have < b.have && a.want < b.want));
        assert!(pairs.iter().all(|pair| have[pair.have] == want[pair.want]));
        pairs
            .iter()
            .map(|pair| char::from(have[pair.have]))
            .collect()
    }

    #[test]
    fn the_longest_common_sequence_is_found_among_equal_things() {
        assert_eq!(common("", "abc"), "");
        assert_eq!(common("abc", "abc"), "abc");
        assert_eq!(common("aaa", "aa"), "aa");
        assert_eq!(common("xaybzc", "abc"), "abc");
        assert_eq!(common("a-b-c-", "-a-b-c"), "a-b-c");
        assert_eq!(common("abcdef", "defabc").len(), 3);
    }

    #[test]
    fn long_lists_are_compared_with_less_care() {
        let have: Vec<usize> = (0..50_000).collect();
        let mut want: Vec<usize> = (0..50_000).map(|n| n + n % 2 * 50_000).collect();
        want.rotate_left(1);
        assert_eq!(common_sequence(&have, &want).len(), 24_999);
    }
}
