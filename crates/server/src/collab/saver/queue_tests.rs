use std::time::Duration;

use zettel_collab::SaveResult::{Failed, Locked, Saved, Unclear};

use super::*;

const fn ms(number: u64) -> Duration {
    Duration::from_millis(number)
}

/// What happens to batches is tested with rooms, in `collab/tests/saving.rs`. This is what a page has been
/// through.
#[test]
fn a_page_is_suspected_until_others_are_saved_and_it_is_not() {
    let is_away = true;
    let steps = [
        // Everybody in the save is suspected, and goes at once, each alone.
        (
            Trouble::None,
            Failed,
            false,
            is_away,
            Trouble::Suspected(0),
            0,
        ),
        // Nothing is saved at all, so it is not this page.
        (
            Trouble::Suspected(0),
            Failed,
            true,
            is_away,
            Trouble::Suspected(1),
            250,
        ),
        (
            Trouble::Suspected(1),
            Unclear,
            true,
            is_away,
            Trouble::Suspected(2),
            500,
        ),
        (
            Trouble::Suspected(9),
            Failed,
            true,
            is_away,
            Trouble::Suspected(10),
            5_000,
        ),
        // Others were saved meanwhile.
        (
            Trouble::Suspected(2),
            Failed,
            true,
            !is_away,
            Trouble::Proven(1),
            250,
        ),
        (
            Trouble::Proven(1),
            Unclear,
            true,
            is_away,
            Trouble::Proven(2),
            500,
        ),
        (
            Trouble::Proven(40),
            Failed,
            true,
            !is_away,
            Trouble::Proven(41),
            5_000,
        ),
        (Trouble::Proven(3), Saved, true, !is_away, Trouble::None, 0),
        (
            Trouble::None,
            Locked,
            false,
            !is_away,
            Trouble::Locked(1),
            20,
        ),
        (
            Trouble::Locked(1),
            Locked,
            false,
            !is_away,
            Trouble::Locked(2),
            40,
        ),
        (
            Trouble::Locked(30),
            Locked,
            false,
            !is_away,
            Trouble::Locked(31),
            250,
        ),
        (Trouble::Locked(4), Saved, false, !is_away, Trouble::None, 0),
    ];
    for (before, result, was_alone, is_away, after, pause) in steps {
        let step = format!("{before:?}, then {result:?}");
        let found = before.after(result, was_alone, is_away);
        assert_eq!((found, found.pause()), (after, ms(pause)), "{step}");
    }
}

#[test]
fn a_page_in_trouble_takes_no_connection_that_others_need() {
    let mut running = Running::default();
    let start = |running: &mut Running, lane| {
        let has_room = running.has_room(lane);
        *running.count(lane) += usize::from(has_room);
        has_room
    };
    let alone = [0; 3].map(|_| start(&mut running, Lane::Alone));
    assert_eq!(alone, [true, true, false]);
    let together = [0; 3].map(|_| start(&mut running, Lane::Together));
    assert_eq!(together, [true, true, false]);
    let retries = [0; 2].map(|_| start(&mut running, Lane::Retry));
    assert_eq!(retries, [true, false]);
}
