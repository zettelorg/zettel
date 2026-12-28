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

/// Somebody types "1" and then "w2;" in front of it, and loses "w2;1" unseen. Their page says that it puts
/// both back, and sends "w2". Much later they type a new word in front of that, the twelfth: "w12;". That
/// is no "w2;" with the "1" in it: the "1" stood behind the word, and neither is there, so the server puts
/// them back.
#[test]
fn a_new_word_is_no_lost_one_with_a_lost_letter_in_it() {
    let start = Spot::Start;
    let word = |who: usize| Step::Type {
        who,
        at: 0,
        spot: start,
    };
    let block = Step::Add { who: 0, at: 0 };
    let steps = [
        word(1),
        Step::Sync { who: 1 },
        Step::Sync { who: 3 },
        Step::Letter {
            who: 3,
            at: 0,
            spot: start,
        },
        // "w2;1w1;", of which the server has "w1;" when the block is deleted.
        word(3),
        Step::Attack {
            attack: Attack::Kill,
            at: 0,
        },
        // Nine words by somebody else, so that the next one is the twelfth.
        word(0),
        block,
        Step::Guards {
            who: 3,
            guard: Guard::SendsPart,
        },
        word(0),
        block,
        block,
        Step::Sync { who: 0 },
        Step::Down { who: 3, frames: 1 },
        word(0),
        block,
        block,
        word(0),
        word(3),
    ];
    let mut world = World::new();
    for browser in &mut world.browsers {
        browser.guard = Guard::Sleeps;
    }
    let done = run(&mut world, &steps);
    assert_eq!(done, Ok(()), "{}", world.trace.join("\n"));
}
