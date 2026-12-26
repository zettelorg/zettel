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
        assert_eq!(add(&mut all, start..end), ranges(new));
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
