use std::ops::Range;

use super::without;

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
