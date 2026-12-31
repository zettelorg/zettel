//! Worlds in which much happens at random, and everybody reads everything at the end of each.
//!
//! The reading is what takes the time, and not the changes: a server answers some 40,000 requests for it. So each world of the
//! usual run is a test of its own. They run side by side, and none has to wait for another.

use std::ops::Range;

use anyhow::{Context as _, Result, ensure};
use tokio::task::JoinSet;

use super::random::{Changes, Reading, world};

/// A number from the environment, for a longer run by hand.
fn setting(name: &str, usual: u64) -> Result<u64> {
    let Ok(value) = std::env::var(name) else {
        return Ok(usual);
    };
    value.parse().with_context(|| format!("{name}={value}"))
}

/// How many worlds there are, and how many tests go through them.
const WORLDS: u64 = 4;

/// How many more there may be, until every kind of change was made.
const MORE_WORLDS: u64 = 4;

/// How much happens in this world. What is there after a while is not what is there after twice as long.
fn changes_in(seed: u64) -> u32 {
    if seed.is_multiple_of(2) { 200 } else { 100 }
}

/// Every fourth world, from this one of the first four on: one in the usual run.
///
/// `ZETTEL_LEAK_WORLDS=200 mise run test:leaks` goes through more of them, from `ZETTEL_LEAK_FIRST` on. A world that failed
/// is made again by its number.
async fn nobody_learns_what_they_cannot_open_from(nth: u64) -> Result<()> {
    let first = setting("ZETTEL_LEAK_FIRST", 1)?;
    let last = first + setting("ZETTEL_LEAK_WORLDS", WORLDS)?;
    let step = usize::try_from(WORLDS)?;
    for seed in (first + nth..last).step_by(step) {
        let mut changes = Changes::new();
        let read = world(seed, changes_in(seed), Reading::AtTheEnd, &mut changes).await?;
        ensure!(read.answers > 10_000, "world {seed}: {read:?}");
        let made: u32 = changes.values().map(|(made, _)| made).sum();
        let refused: u32 = changes.values().map(|(_, refused)| refused).sum();
        ensure!(made > 40 && refused > 20, "{changes:?} proves little");
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nobody_learns_what_they_cannot_open() -> Result<()> {
    nobody_learns_what_they_cannot_open_from(0).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nor_does_anybody_in_the_second_world() -> Result<()> {
    nobody_learns_what_they_cannot_open_from(1).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nor_does_anybody_in_the_third_world() -> Result<()> {
    nobody_learns_what_they_cannot_open_from(2).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nor_does_anybody_in_the_fourth_world() -> Result<()> {
    nobody_learns_what_they_cannot_open_from(3).await
}

/// Goes through these worlds side by side: each has a database of its own.
async fn go_through(worlds: Range<u64>, reading: Reading, changes: &mut Changes) -> Result<()> {
    let mut going = JoinSet::new();
    for seed in worlds {
        going.spawn(async move {
            let mut changes = Changes::new();
            world(seed, changes_in(seed), reading, &mut changes).await?;
            anyhow::Ok(changes)
        });
    }
    while let Some(more) = going.join_next().await {
        for (what, (made, refused)) in more?? {
            let all = changes.entry(what).or_default();
            *all = (all.0 + made, all.1 + refused);
        }
    }
    Ok(())
}

/// The same worlds as above, which are the same each time, and nobody reads anything.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_kind_of_change_happens_in_these_worlds() -> Result<()> {
    let mut changes = Changes::new();
    go_through(1..1 + WORLDS, Reading::Never, &mut changes).await?;
    if is_varied(&changes).is_err() {
        // What is rare may not happen in the first ones, and any change to the fixtures shuffles them.
        let more = 1 + WORLDS..1 + WORLDS + MORE_WORLDS;
        go_through(more, Reading::AtTheEnd, &mut changes).await?;
    }
    println!("made and refused: {changes:?}");
    is_varied(&changes)
}

/// Fails if a kind of change that matters for access was never made, so that a mistake in how the requests
/// are written does not go unseen.
fn is_varied(changes: &Changes) -> Result<()> {
    for what in [
        "create",
        "move",
        "move two",
        "share",
        "restrict",
        "trash",
        "come in",
        "tag",
        "tag two",
        "untag",
        "publish",
        "delete a tag",
        "write",
        "write anew",
        "duplicate",
        "name a version",
        "restore a version",
        "set a value",
        "make a row",
        "drag a row",
    ] {
        let made = changes.get(what).is_some_and(|(made, _)| *made > 0);
        ensure!(made, "no `{what}` succeeded: {changes:?}");
    }
    Ok(())
}
