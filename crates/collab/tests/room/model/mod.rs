//! Random people, tabs, delays, broken connections, crashes at every step, unclear commits, outages,
//! restored backups and attackers, checked against a list of the words that must exist.
//!
//! A failure prints its seed and the shortest list of steps that still fails. To run it again, or to
//! run many cases:
//!
//! ```text
//! ZETTEL_ROOM_SEED=1234 cargo nextest run -p zettel-collab model
//! ZETTEL_ROOM_CASES=20000 cargo nextest run --release -p zettel-collab --no-capture model
//! ```

mod attacks;
mod browser;
mod events;
mod found;
mod oracle;
mod programs;
mod sockets;
mod steps;
mod store;
mod world;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use proptest::collection::vec;
use proptest::option;
use proptest::strategy::Strategy;
use proptest::test_runner::{Config, RngSeed, TestCaseError, TestError, TestRunner};

use browser::Guard;
use steps::{
    Attack, Spot, Step, a_hostile_step, a_step, a_step_among_programs, a_step_of_a_dying_room,
    a_step_of_honest_people, a_step_of_those_who_undo,
};
use world::{Checked, World};
use zettel_api::AccessLevel;

/// Does one step. What makes no sense at the moment does nothing.
fn step(world: &mut World, step: Step) -> Checked {
    match step {
        Step::Type { who, at, spot } => type_in(world, who, at, spot),
        Step::Letter { who, at, spot } => type_letter(world, who, at, spot),
        Step::Erase { who, at, rescued } => erase(world, who, at, rescued),
        Step::Add { who, at } => add(world, who, at),
        Step::Delete { who, at } => delete(world, who, at),
        Step::Move { who, from, to } => move_block(world, who, from, to),
        Step::Flush { who } => world.browsers[who].flush(),
        Step::Sync { who } => return world.sync(who),
        Step::Up { who, frames } => return (0..frames).try_for_each(|_| world.up(who)),
        Step::Down { who, frames } => return (0..frames).try_for_each(|_| world.down(who)),
        Step::Disconnect { who } => world.disconnect(who),
        Step::Notice => return world.notice(),
        Step::Join { who } => return world.join(who),
        Step::EverybodyLeaves => return world.everybody_leaves(),
        Step::Reload { who } => world.reload(who),
        Step::Guards { who, guard } => world.browsers[who].guard = guard,
        Step::Again { who } => again(world, who),
        Step::LoseBatch { late } => world.lose_batch(late),
        Step::LateCommit => return world.commit_late(),
        Step::Level { who, edit } => {
            let level = if edit {
                AccessLevel::Edit
            } else {
                AccessLevel::View
            };
            return world.set_level(who, level);
        }
        Step::Take => world.take(),
        Step::Commit(commit) => return world.commit(commit),
        Step::Hear => return world.hear(),
        Step::Save => return world.save(),
        Step::SlowSave { ms } => return world.slow_save(Duration::from_millis(ms)),
        Step::Flood { updates } => return world.flood(updates),
        Step::Work => return world.work().map(|_| ()),
        Step::Api { at, is_possible } => return world.api(at, is_possible),
        Step::Program { at, deed } => return world.program(at, deed),
        Step::Wait { ms } => return world.wait(Duration::from_millis(ms)),
        Step::Crash => world.crash(),
        Step::RoomDies => {
            world.room_dies()?;
            return world.everybody_comes();
        }
        Step::CommitOfTheDead => return world.commit_of_the_dead(),
        Step::Outage { on } => world.set_down(on),
        Step::Compact => world.compact(),
        Step::Clean => world.clean(),
        Step::Backup => world.back_up(),
        Step::Restore => world.restore(),
        Step::Attack { attack, at } => return attacks::attack(world, attack, at),
    }
    Ok(())
}

/// Whether this person can type at the moment, and into how many blocks. Somebody who has been live
/// once can go on while offline.
fn blocks(world: &World, who: usize) -> Option<usize> {
    let browser = &world.browsers[who];
    let can_edit =
        browser.level >= AccessLevel::Edit && !browser.is_refused && browser.point.is_some();
    let is_joining = matches!(browser.link, browser::Link::Joining(_));
    (can_edit && !is_joining).then(|| browser.editor.blocks().len())
}

fn type_in(world: &mut World, who: usize, at: usize, spot: Spot) {
    match blocks(world, who) {
        None => {}
        Some(0) => add(world, who, 0),
        Some(count) => {
            let word = world.oracle.word();
            type_at(world, who, at % count, spot, &word, vec![word.clone()]);
        }
    }
}

/// The letter "1" is no word, so nobody misses it, but it is in many. Words are looked for in one piece,
/// and behind a "1" there begins none.
fn type_letter(world: &mut World, who: usize, at: usize, spot: Spot) {
    if let Some(count) = blocks(world, who).filter(|count| *count > 0) {
        type_at(world, who, at % count, spot, "1", Vec::new());
    }
}

fn type_at(
    world: &mut World,
    who: usize,
    block: usize,
    spot: Spot,
    typed: &str,
    words: Vec<String>,
) {
    let browser = &mut world.browsers[who];
    let text = &browser.editor.blocks()[block].text;
    let offset = match spot {
        Spot::Start => 0,
        // Behind a word, so that all of them stay in one piece.
        Spot::Middle => text[..text.len() / 2].rfind(';').map_or(0, |end| end + 1),
        Spot::End => text.len(),
    };
    browser.change(words, |editor| editor.type_at(block, offset as u64, typed));
}

fn add(world: &mut World, who: usize, at: usize) {
    if let Some(count) = blocks(world, who) {
        let word = world.oracle.word();
        let id = format!("b-{}", word.trim_end_matches([';', ',']));
        let typed = vec![word.clone()];
        let browser = &mut world.browsers[who];
        browser.change(typed, |editor| {
            editor.add_block(at % (count + 1), &id, &word)
        });
    }
}

/// Deletes one word, wherever this person sees it: what the guard has just put back, or any.
fn erase(world: &mut World, who: usize, at: usize, rescued: bool) {
    if blocks(world, who).is_none() {
        return;
    }
    let browser = &mut world.browsers[who];
    let blocks = browser.editor.blocks();
    let words = blocks.iter().enumerate().flat_map(|(index, block)| {
        let ends = block.text.match_indices(';').map(|(end, _)| end + 1);
        // There can be a part of another word in front of it.
        let start = |end: usize| block.text[..end].rfind('w');
        ends.filter_map(move |end| Some((index, start(end)?, end)))
    });
    let is_wanted = |(index, start, end): &(usize, usize, usize)| {
        let word = &blocks[*index].text[*start..*end];
        !rescued
            || browser
                .rescued
                .as_deref()
                .is_some_and(|text| text.contains(word))
    };
    let words: Vec<_> = words.filter(is_wanted).collect();
    let Some((index, start, end)) = words.get(at % words.len().max(1)).copied() else {
        return;
    };
    let word = blocks[index].text[start..end].to_owned();
    browser.change(Vec::new(), |editor| {
        editor.erase_in(index, start as u64, (end - start) as u64)
    });
    world.oracle.deleted.insert(word);
}

fn again(world: &mut World, who: usize) {
    if blocks(world, who).is_some() && world.browsers[who].do_again() {
        world.count("done again");
    }
}

fn delete(world: &mut World, who: usize, at: usize) {
    let Some(count) = blocks(world, who).filter(|count| *count > 0) else {
        return;
    };
    let browser = &mut world.browsers[who];
    let text = browser.editor.blocks().remove(at % count).text;
    browser.change(Vec::new(), |editor| editor.delete_block(at % count));
    let seen = world
        .oracle
        .typed
        .iter()
        .filter(|word| text.contains(word.as_str()));
    let seen: Vec<_> = seen.cloned().collect();
    world.oracle.deleted.extend(seen);
}

fn move_block(world: &mut World, who: usize, from: usize, to: usize) {
    if let Some(count) = blocks(world, who).filter(|count| *count > 1) {
        let browser = &mut world.browsers[who];
        browser.change(Vec::new(), |editor| {
            editor.move_block(from % count, to % count)
        });
    }
}

/// How often what happened.
type Counts = BTreeMap<&'static str, u32>;

/// Runs the steps, then lets everything come to rest.
fn run(world: &mut World, steps: &[Step]) -> Checked {
    go_through(world, steps)?;
    world.trace.push("The end".to_owned());
    world
        .finish()
        .map_err(|error| format!("at the end: {error}"))
}

fn go_through(world: &mut World, steps: &[Step]) -> Checked {
    world.begin()?;
    for (index, next) in steps.iter().enumerate() {
        world.trace.push(format!("{next:?}"));
        let done = step(world, *next).and_then(|()| world.check_rights());
        done.map_err(|error| format!("step {index}: {error}"))?;
    }
    Ok(())
}

fn number_in(variable: &str) -> Option<u64> {
    let text = std::env::var(variable).ok()?;
    Some(text.parse().expect("a number"))
}

/// How many cases a seed makes, and of how many steps each, if nobody says otherwise.
const CASES: (u64, u64) = (256, 60);

/// Runs many cases, and prints the seed and the shortest one if any fails.
fn check(a_step: impl Strategy<Value = Step>, run: impl Fn(&mut World, &[Step]) -> Checked) {
    let clock = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let seed = number_in("ZETTEL_ROOM_SEED").unwrap_or(u64::from(clock.subsec_nanos()));
    let cases = number_in("ZETTEL_ROOM_CASES").unwrap_or(CASES.0);
    let steps = number_in("ZETTEL_ROOM_STEPS").unwrap_or(CASES.1);
    check_cases(seed, (cases, steps), a_step, run);
}

fn check_cases(
    seed: u64,
    (cases, steps): (u64, u64),
    a_step: impl Strategy<Value = Step>,
    run: impl Fn(&mut World, &[Step]) -> Checked,
) {
    let mut runner = TestRunner::new(Config {
        cases: cases.try_into().unwrap(),
        rng_seed: RngSeed::Fixed(seed),
        failure_persistence: None,
        max_shrink_iters: 20_000,
        ..Config::default()
    });
    let counts = RefCell::new(Counts::new());
    let steps = vec(
        option::weighted(0.9, a_step),
        usize::try_from(steps).unwrap(),
    );
    let result = runner.run(&steps, |steps| {
        let steps: Vec<_> = steps.into_iter().flatten().collect();
        let mut counts = counts.borrow_mut();
        let mut world = World::new();
        run(&mut world, &steps).map_err(TestCaseError::fail)?;
        for (what, count) in &world.counts {
            *counts.entry(what).or_default() += count;
        }
        let words = u32::try_from(world.oracle.typed.len()).unwrap();
        *counts.entry("words").or_default() += words;
        Ok(())
    });
    if let Err(error) = result {
        let mut report = format!("ZETTEL_ROOM_SEED={seed}\n");
        match error {
            TestError::Fail(why, steps) => {
                let _ = writeln!(report, "{why}");
                let steps: Vec<_> = steps.into_iter().flatten().collect();
                let mut world = World::new();
                // If it panics, that has been printed, and here it must not hide the steps.
                let again = AssertUnwindSafe(|| run(&mut world, &steps));
                let _ = catch_unwind(again);
                let _ = writeln!(report, "{}", world.trace.join("\n"));
                steps.iter().for_each(|step| {
                    let _ = writeln!(report, "    Step::{step:?},");
                });
            }
            TestError::Abort(why) => report.push_str(&why.to_string()),
        }
        panic!("{report}");
    }
    println!("seed {seed}, {cases} cases: {:#?}", counts.borrow());
}

#[test]
fn whatever_happens_saved_text_is_stored_and_no_text_is_lost() {
    check(a_step(), run);
}

/// Programs read the page, and add to it, correct it and replace it, while people type, also into what a program
/// is about to remove. Whatever a program removes, it has read.
#[test]
fn whatever_programs_write_nobody_loses_a_word_that_they_have_not_read() {
    check(a_step_among_programs(), run);
}

/// The same on pages that have room for a few words more at most.
#[test]
fn nothing_is_lost_on_a_page_that_is_nearly_full() {
    check(a_step(), |world, steps| {
        world.document_bytes = 900;
        run(world, steps)
    });
}

/// The page of somebody has not heard yet that the server has put back what they had typed. They undo
/// it and do it again, so that there are two blocks of one name, and the old letters are deleted.
#[test]
fn whoever_undoes_and_does_it_again_keeps_the_last() {
    check(a_step_of_those_who_undo(), |world, steps| {
        for browser in &mut world.browsers {
            browser.guard = Guard::Sleeps;
        }
        run(world, steps)
    });
}

/// The database and the server see to it that no room is opened past a save. If they did not, the text of both
/// rooms would still be there.
#[test]
fn nothing_is_lost_when_a_room_dies_in_a_save() {
    check(a_step_of_a_dying_room(), run);
}

/// When everybody is there, their own pages put back what others have deleted unseen, and say so in
/// a way that the server understands. If it did not, the text would be on the page twice, or come
/// back after its author had deleted it.
#[test]
fn the_server_leaves_honest_pages_to_themselves() {
    check(a_step_of_honest_people(), left_to_themselves);
}

/// The same when each page puts a text back as an editor does that has a mark in it: in two strings, of
/// which the second one stands behind the first.
#[test]
fn the_server_leaves_honest_pages_to_themselves_that_put_text_back_with_marks() {
    check(a_step_of_honest_people(), |world, steps| {
        for browser in &mut world.browsers {
            browser.guard = Guard::Marks;
        }
        left_to_themselves(world, steps)
    });
}

fn left_to_themselves(world: &mut World, steps: &[Step]) -> Checked {
    world.many_clients = 1_000;
    run(world, steps)?;
    match world.counts.get("put back") {
        None => Ok(()),
        Some(_) => Err("the server has put back what a page was to put back".to_owned()),
    }
}

/// The seeds with which the server did not leave them to themselves once, the first one first. A seed makes the
/// same cases only as long as the steps of honest people are the same, so what one has found is a test with its
/// steps as well, like the one below.
const SEEDS_OF_HONEST_PEOPLE: [u64; 1] = [382_382_417];

#[test]
fn the_server_leaves_honest_pages_to_themselves_with_the_seeds_that_found_a_fault() {
    for seed in SEEDS_OF_HONEST_PEOPLE {
        check_cases(seed, CASES, a_step_of_honest_people(), left_to_themselves);
    }
}

/// Somebody moves a block, so that its sentence is theirs in one piece, and types a letter in front of it. The
/// block is deleted by somebody who names nothing of that. Before the page of the author has put both back,
/// a third person deletes a word of the sentence, which that page cannot know: it puts back what it saw.
#[test]
fn a_page_puts_back_a_sentence_that_has_lost_a_word_since_and_the_server_adds_nothing() {
    let start = Spot::Start;
    let steps = [
        // "w3;w2;w1;" in one block, and another block, so that there is something to move.
        Step::Type {
            who: 0,
            at: 0,
            spot: start,
        },
        Step::Type {
            who: 0,
            at: 0,
            spot: start,
        },
        Step::Type {
            who: 0,
            at: 0,
            spot: start,
        },
        Step::Add { who: 0, at: 1 },
        Step::Sync { who: 0 },
        Step::Down { who: 1, frames: 1 },
        Step::Move {
            who: 1,
            from: 0,
            to: 1,
        },
        Step::Letter {
            who: 1,
            at: 1,
            spot: start,
        },
        Step::Sync { who: 1 },
        // The third person sees that, and deletes "w2;". Nobody has heard of it when the block dies.
        Step::Down { who: 3, frames: 2 },
        Step::Erase {
            who: 3,
            at: 2,
            rescued: false,
        },
        Step::Attack {
            attack: Attack::Kill,
            at: 1,
        },
        Step::Save,
        // The author's page puts back "1w3;w2;w1;". The deleted word is stored before that arrives.
        Step::Down { who: 1, frames: 1 },
        Step::Sync { who: 3 },
        Step::Sync { who: 1 },
    ];
    let mut world = World::new();
    world.many_clients = 1_000;
    run(&mut world, &steps).unwrap();
    let trace = world.trace.join("\n");
    assert_eq!(world.counts.get("put back"), None, "{trace}");
}

/// However few bytes somebody sends, the room says how much memory it needs because of them, and every
/// limit asks that. The truth is what the allocator gets back when the room goes.
#[test]
fn a_room_takes_no_more_memory_than_it_says() {
    check(a_hostile_step(), |world, steps| {
        world.share_bytes = 60_000;
        go_through(world, steps)?;
        world.weigh()
    });
}
