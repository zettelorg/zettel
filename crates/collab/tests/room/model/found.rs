//! Steps that have found a fault once, each as a test of its own.

use super::*;

/// Somebody loses "1w2;" unseen. Their page says that it puts all of it back, and sends "1w2". In the same
/// update they type a new word in front of it, "w3;". The ";" of that word is none of the lost one: "w2;" is
/// not there, so the server puts it back.
#[test]
fn a_new_word_completes_no_lost_one_of_which_a_part_has_arrived() {
    let start = Spot::Start;
    let steps = [
        Step::Type {
            who: 0,
            at: 0,
            spot: start,
        },
        Step::Sync { who: 0 },
        // "w2;w1;", and the third person has seen "w1;" only when they delete the block.
        Step::Type {
            who: 0,
            at: 0,
            spot: start,
        },
        Step::Down { who: 3, frames: 1 },
        Step::Delete { who: 3, at: 0 },
        Step::Guards {
            who: 0,
            guard: Guard::SendsPart,
        },
        Step::Letter {
            who: 0,
            at: 0,
            spot: start,
        },
        // "w1;" dies unseen before that is known, and the note of it goes when it is.
        Step::Attack {
            attack: Attack::Kill,
            at: 0,
        },
        Step::Save,
        Step::Sync { who: 3 },
        Step::Sync { who: 0 },
        Step::Type {
            who: 0,
            at: 0,
            spot: start,
        },
    ];
    let mut world = World::new();
    for browser in &mut world.browsers {
        browser.guard = Guard::Sleeps;
    }
    let done = run(&mut world, &steps);
    assert_eq!(done, Ok(()), "{}", world.trace.join("\n"));
}
