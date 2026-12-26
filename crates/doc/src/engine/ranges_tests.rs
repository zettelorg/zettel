use std::ops::Range;

use super::{add, contains, of, union, within, without};

fn ranges(ends: &[(u64, u64)]) -> Vec<Range<u64>> {
    ends.iter().map(|(start, end)| *start..*end).collect()
}

#[test]
fn ranges_are_taken_from_each_other() {
    let three = [(2, 6), (8, 12), (20, 21)];
    let check = |from: &[_], others: &[_], left: &[_]| {
        assert_eq!(without(&ranges(from), &ranges(others)), ranges(left));
    };
    check(&three, &[], &three);
    check(&three, &[(0, 30)], &[]);
    check(
        &three,
        &[(3, 4), (5, 9), (20, 21)],
        &[(2, 3), (4, 5), (9, 12)],
    );
    check(&three, &[(0, 2), (6, 8), (12, 20)], &three);
    check(
        &[(0, 10)],
        &[(2, 3), (4, 5), (9, 12)],
        &[(0, 2), (3, 4), (5, 9)],
    );
    check(&[(0, 3), (4, 6)], &[(1, 9)], &[(0, 1)]);
}

#[test]
fn ranges_that_overlap_become_one() {
    let merged = union([(7, 4..9), (7, 0..2), (3, 1..2), (7, 5..6), (7, 9..10)]);
    assert_eq!(of(&merged, 7), ranges(&[(0, 2), (4, 10)]));
    assert_eq!(of(&merged, 3), ranges(&[(1, 2)]));
    assert!(of(&merged, 4).is_empty());
}

#[test]
fn ranges_are_cut_to_a_stretch() {
    let three = ranges(&[(2, 6), (8, 12), (20, 21)]);
    assert_eq!(within(&three, &(4..9)), ranges(&[(4, 6), (8, 9)]));
    assert_eq!(within(&three, &(6..8)), []);
    assert!(contains(&three, 2) && contains(&three, 20));
    assert!(!contains(&three, 6) && !contains(&three, 21));
}

#[test]
fn clocks_are_added_once() {
    let mut all = Vec::new();
    let mut check = |start, end, new: &[_], left: &[_]| {
        assert_eq!(
            add(&mut all, std::slice::from_ref(&(start..end))),
            ranges(new)
        );
        assert_eq!(all, ranges(left));
    };
    check(4, 6, &[(4, 6)], &[(4, 6)]);
    check(4, 6, &[], &[(4, 6)]);
    check(10, 12, &[(10, 12)], &[(4, 6), (10, 12)]);
    check(0, 2, &[(0, 2)], &[(0, 2), (4, 6), (10, 12)]);
    // One that touches, one in between, and one over everything.
    check(6, 7, &[(6, 7)], &[(0, 2), (4, 7), (10, 12)]);
    check(5, 11, &[(7, 10)], &[(0, 2), (4, 12)]);
    check(0, 20, &[(2, 4), (12, 20)], &[(0, 20)]);
    check(3, 9, &[], &[(0, 20)]);
}

/// A million letters, of which first every other one of the second half goes, and then of the first.
#[test]
fn many_ranges_before_many_others_are_no_trouble() {
    let every_other = |from: u64| {
        (from..from + 250_000)
            .map(|at| 2 * at..2 * at + 1)
            .collect()
    };
    let mut known: Vec<Range<u64>> = every_other(250_000);
    let start = std::time::Instant::now();
    let new: Vec<Range<u64>> = every_other(0);
    assert_eq!(add(&mut known, &new), new);
    assert_eq!(known.len(), 500_000);
    assert!(start.elapsed().as_secs() < 2);
}

/// Compared with a set of clocks, with ranges that touch, overlap and lie in each other.
#[test]
fn adding_ranges_is_adding_clocks() {
    use std::collections::BTreeSet;
    let ranges = |mut bits: u64| {
        let clocks = std::iter::from_fn(move || {
            let is_in = bits % 2 == 1;
            bits /= 2;
            Some(is_in)
        });
        let clocks = clocks.take(12).enumerate().filter(|(_, is_in)| *is_in);
        let clocks: Vec<_> = clocks
            .map(|(clock, _)| (7, clock as u64..clock as u64 + 1))
            .collect();
        union(clocks).remove(&7).unwrap_or_default()
    };
    let all = |ranges: &[Range<u64>]| ranges.iter().cloned().flatten().collect::<BTreeSet<_>>();
    for step in 0..40_000_u64 {
        let mixed = step.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 20;
        let (mut known, clocks) = (ranges(mixed), ranges(mixed >> 12));
        let (before, wanted) = (all(&known), all(&clocks));
        let new = add(&mut known, &clocks);
        assert_eq!(all(&new), &wanted - &before);
        assert_eq!(all(&known), &before | &wanted);
        assert!(
            known.windows(2).all(|pair| pair[0].end < pair[1].start),
            "{known:?}"
        );
    }
}
