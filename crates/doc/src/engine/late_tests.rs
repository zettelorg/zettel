use super::*;
use crate::engine::update::Step;

fn id(clock: u64) -> Id {
    Id { client: 7, clock }
}

fn one(clocks: Range<u64>) -> Vec<Range<u64>> {
    std::iter::once(clocks).collect()
}

/// Every row as clocks, for letters that were typed next to these.
fn rows(typed: &[(u64, Option<u64>, Option<u64>)], known: u64) -> Vec<Vec<Range<u64>>> {
    let step = |(len, left, right): &(u64, Option<u64>, Option<u64>)| Step {
        len: *len,
        place: Place::Beside {
            left: left.map(id),
            right: right.map(id),
        },
        holds: Holds::Mark,
    };
    let update = UpdateScan {
        sections: vec![Section {
            client: 7,
            start: 10,
            steps: typed.iter().map(step).collect(),
        }],
        ..UpdateScan::default()
    };
    let mut clocks = Clocks::default();
    clocks.raise(7, known);
    let rows = Rows::read(&update, &clocks);
    let clocks = rows
        .all()
        .map(|row| row.map(|(_, clocks)| clocks).collect());
    clocks.collect()
}

#[test]
fn letters_read_where_they_were_typed() {
    // At the end of something that was there, and then at its start.
    let two = [(3, Some(5), None), (3, None, Some(0))];
    assert_eq!(rows(&two, 10), [one(10..13), one(13..16)]);
    // One letter after the other, then one in the middle, one at the start, and one behind that.
    let word = [
        (1, Some(5), None),
        (1, Some(10), None),
        (1, Some(11), None),
        (1, Some(10), Some(11)),
        (1, Some(5), Some(10)),
        (1, Some(14), Some(10)),
    ];
    assert_eq!(
        rows(&word, 10),
        [vec![14..15, 15..16, 10..11, 13..14, 11..13]]
    );
    // The first letter is known, so that the next one is next to something that is not in here.
    assert_eq!(rows(&word[..3], 11), [one(11..13)]);
    // Before a letter in the middle of what came in one go.
    let cut = [(4, Some(5), None), (1, Some(3), Some(12))];
    assert_eq!(rows(&cut, 10), [vec![10..12, 14..15, 12..14]]);
}

/// Every new letter in the middle of the last one's place cuts something.
#[test]
fn a_hundred_thousand_cuts_are_no_trouble() {
    let mut typed = vec![(100_000, Some(5), None)];
    typed.extend((0..100_000).map(|at| (1, Some(10 + at), Some(11 + at))));
    let start = std::time::Instant::now();
    let rows = rows(&typed, 10);
    assert_eq!((rows.len(), rows[0].len()), (1, 200_000));
    assert!(start.elapsed().as_secs() < 5);
}
