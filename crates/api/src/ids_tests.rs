use std::time::{Duration, SystemTime, UNIX_EPOCH};

use uuid::Uuid;

use super::CommentId;

const DAY: u64 = 86_400_000;

fn at(millisecond: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(millisecond)
}

/// The millisecond that an id says.
fn time_of(id: CommentId) -> u128 {
    id.0.as_u128() >> 80
}

#[test]
fn a_comment_id_is_of_its_moment_while_the_clock_is_past_the_newest() {
    let first = CommentId::after(None, at(DAY)).unwrap();
    let second = CommentId::after(Some(first), at(DAY + 1)).unwrap();
    assert_eq!(
        (time_of(first), time_of(second)),
        (DAY.into(), (DAY + 1).into())
    );
    assert!(first < second);
    assert_eq!(first.0.get_version_num(), 7);
}

/// **Within a thread a later comment has the larger id.** The clock may be a day behind the newest comment,
/// in its millisecond, or before every id there is: each id is after the one before it, and of no later time
/// than it has to be.
#[test]
fn a_comment_id_is_after_the_newest_whatever_the_clock_says() {
    let newest = CommentId::after(None, at(DAY)).unwrap();
    for now in [at(1), at(DAY), UNIX_EPOCH - Duration::from_secs(1)] {
        let mut last = newest;
        for written in 1..=300 {
            let next = CommentId::after(Some(last), now).unwrap();
            assert!(next > last, "{next:?} after {last:?}");
            assert!(time_of(next) <= u128::from(DAY) + written);
            assert_eq!(next.0.get_version_num(), 7);
            last = next;
        }
        // A clock that is behind gives one millisecond to each.
        if now != at(DAY) {
            assert_eq!(time_of(last), u128::from(DAY) + 300);
        }
    }
}

/// An id that the clock of no server made is an id like any other to this.
#[test]
fn a_comment_id_is_after_one_that_no_clock_made_and_none_is_after_the_last() {
    let odd = CommentId(Uuid::from_u128((7 << 80) | (u128::MAX >> 48)));
    let next = CommentId::after(Some(odd), at(3)).unwrap();
    assert!(next > odd);
    assert_eq!(time_of(next), 8);
    assert_eq!(CommentId::after(Some(CommentId(Uuid::max())), at(3)), None);
}
