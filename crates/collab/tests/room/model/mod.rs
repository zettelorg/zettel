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

mod browser;
mod events;
mod oracle;
mod sockets;
mod steps;
mod store;
mod world;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use proptest::collection::vec;
use proptest::option;
use proptest::test_runner::{Config, RngSeed, TestCaseError, TestError, TestRunner};

use crate::support::editor::Editor;
use crate::support::fragile::BOOM;
use steps::{Attack, Step, a_step};
use world::{Checked, World};
use zettel_api::AccessLevel;

/// Does one step. What makes no sense at the moment does nothing.
fn step(world: &mut World, step: Step) -> Checked {
    match step {
        Step::Type { who, at, end } => type_in(world, who, at, end),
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
        Step::Reload { who } => reload(world, who),
        Step::Guards { who, on } => world.browsers[who].guards = on,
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
        Step::Work => return world.work().map(|_| ()),
        Step::Api { at, is_possible } => return world.api(at, is_possible),
        Step::Wait { ms } => return world.wait(Duration::from_millis(ms)),
        Step::Crash => world.crash(),
        Step::Outage { on } => world.set_down(on),
        Step::Compact => world.compact(),
        Step::Clean => world.clean(),
        Step::Backup => world.back_up(),
        Step::Restore => world.restore(),
        Step::Attack { attack, at } => return do_attack(world, attack, at),
    }
    Ok(())
}

/// Whether this person can type at the moment, and into how many blocks. Somebody who has been live
/// once can go on while offline.
fn blocks(world: &World, who: usize) -> Option<usize> {
    let browser = &world.browsers[who];
    let can_edit = browser.level >= AccessLevel::Edit && browser.point.is_some();
    let is_joining = matches!(browser.link, browser::Link::Joining(_));
    (can_edit && !is_joining).then(|| browser.editor.blocks().len())
}

fn type_in(world: &mut World, who: usize, at: usize, end: bool) {
    match blocks(world, who) {
        None => {}
        Some(0) => add(world, who, 0),
        Some(count) => {
            let word = world.oracle.word();
            let typed = vec![word.clone()];
            let browser = &mut world.browsers[who];
            browser.change(typed, |editor| editor.type_in(at % count, end, &word));
        }
    }
}

fn add(world: &mut World, who: usize, at: usize) {
    if let Some(count) = blocks(world, who) {
        let word = world.oracle.word();
        let id = format!("b-{word}");
        let typed = vec![word.clone()];
        let browser = &mut world.browsers[who];
        browser.change(typed, |editor| {
            editor.add_block(at % (count + 1), &id, &word)
        });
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

/// Loads the page again. If something is unsaved, the browser asks, and this person insists.
fn reload(world: &mut World, who: usize) {
    world.disconnect(who);
    let client = world.fresh_client();
    let old = &world.browsers[who];
    let abandoned: Vec<_> = old.unsaved_words().cloned().collect();
    world.oracle.given_up.extend(abandoned);
    world.browsers[who] = browser::Browser::new(old.who, client);
}

fn do_attack(world: &mut World, attack: Attack, at: usize) -> Checked {
    let id = world.fresh_client();
    let mut editor = Editor::new(id);
    let everything = zettel_doc::engine::DocEngine::diff(&world.db.document(), &[0]).unwrap();
    editor.receive(&everything);
    let victim = world.browsers[at % world.browsers.len()].client;
    let update = match attack {
        Attack::Garbage => {
            let mut update = editor.add_block(0, "x", "garbage");
            let index = at * 7 % update.len();
            update[index] ^= 0x15;
            update
        }
        Attack::Forged | Attack::StolenId => {
            let mut forger = Editor::new(victim);
            forger.receive(&everything);
            forger.add_block(0, "x", "in the name of somebody else")
        }
        Attack::Trap => {
            editor.add_block(0, "x", "never sent");
            editor.type_in(0, true, "waits")
        }
        Attack::Break => editor.add_block(0, "x", BOOM),
        Attack::Kill => match editor.blocks().len() {
            0 => return Ok(()),
            count => editor.kill_without_naming(at % count),
        },
    };
    let id = if attack == Attack::StolenId {
        victim
    } else {
        id
    };
    if attack == Attack::StolenId && !world.db.owners.contains_key(&crate::support::client(id)) {
        // Ids are random, so nobody guesses one that was never seen.
        return Ok(());
    }
    world.attack(id, update)
}

/// How often what happened.
type Counts = BTreeMap<&'static str, u32>;

/// Runs the steps, then lets everything come to rest.
fn run(world: &mut World, steps: &[Step]) -> Checked {
    world.begin()?;
    for (index, next) in steps.iter().enumerate() {
        world.trace.push(format!("{next:?}"));
        step(world, *next).map_err(|error| format!("step {index}: {error}"))?;
    }
    world.trace.push("The end".to_owned());
    world
        .finish()
        .map_err(|error| format!("at the end: {error}"))
}

fn number_in(variable: &str) -> Option<u64> {
    let text = std::env::var(variable).ok()?;
    Some(text.parse().expect("a number"))
}

#[test]
fn whatever_happens_saved_text_is_stored_and_no_text_is_lost() {
    let clock = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let seed = number_in("ZETTEL_ROOM_SEED").unwrap_or(u64::from(clock.subsec_nanos()));
    let cases = number_in("ZETTEL_ROOM_CASES").unwrap_or(256);
    let steps = number_in("ZETTEL_ROOM_STEPS").unwrap_or(60);
    let mut runner = TestRunner::new(Config {
        cases: cases.try_into().unwrap(),
        rng_seed: RngSeed::Fixed(seed),
        failure_persistence: None,
        max_shrink_iters: 20_000,
        ..Config::default()
    });
    let counts = RefCell::new(Counts::new());
    let steps = vec(
        option::weighted(0.9, a_step()),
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
                let _ = run(&mut world, &steps);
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
