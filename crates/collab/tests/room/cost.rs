//! What the worst inputs cost. Run by hand, in a release build:
//!
//! ```text
//! cargo nextest run --release -p zettel-collab --run-ignored only --no-capture cost
//! ```

use std::time::{Duration, Instant};

use zettel_api::AccessLevel;
use zettel_collab::Input;
use zettel_doc::engine::DocEngine;

use crate::support::rig::{Rig, Tab};

fn took(what: &str, work: impl FnOnce()) -> Duration {
    let start = Instant::now();
    work();
    let took = start.elapsed();
    println!("{what}: {took:?}");
    took
}

/// A table of one person, which another tab deletes without naming anything in it. The first one is
/// gone, so the room has to put all of it back at once.
fn kill_a_table(cells: usize) {
    let mut rig = Rig::new();
    let mallory = rig.join(1, 1);
    rig.send(&mallory, mallory.editor.add_table(cells));
    rig.save_all();
    rig.input(Input::Leave(mallory.peer));
    let mut other = rig.join(2, 1);
    rig.read(&mut other);
    let update = other.editor.kill_without_naming(0);
    let bytes = update.len();
    took(&format!("{cells} cells killed with {bytes} bytes"), || {
        rig.send(&other, update);
    });
    println!("  rows: {}", rig.db.last());
    let slot = rig.room.slot();
    println!("  unsaved: {:?}", slot.unsaved());
}

/// So many notes on a page with so many blocks, all of which belong to somebody who types on.
fn with_notes(notes: usize, blocks: usize) -> (Rig, Tab) {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    rig.send(&ana, ana.editor.add_blocks(blocks, "a"));
    rig.save_all();
    let mut bob = rig.join(2, 2);
    rig.read(&mut bob);
    for _ in 0..notes {
        let update = bob.editor.kill_without_naming(0);
        bob.editor.delete_block(0);
        rig.send(&bob, update);
    }
    rig.save_all();
    println!("{} notes, {blocks} blocks", rig.db.notes.len());
    (rig, ana)
}

#[test]
#[ignore = "prints timings"]
fn cost_of_a_table() {
    for cells in [1_000, 1_001, 32_000, 200_000] {
        kill_a_table(cells);
    }
}

#[test]
#[ignore = "prints timings"]
fn cost_of_notes() {
    let (mut rig, ana) = with_notes(1_000, 20_000);
    let bytes = rig.db.document().diff(&[0]).unwrap().len();
    println!("  the page has {bytes} bytes");
    let update = ana.editor.type_in(5_000, true, "a");
    took("one letter", || rig.send(&ana, update));
    let (peer, level) = (ana.peer, AccessLevel::View);
    took("the notes go to the server", || {
        rig.input(Input::Level { peer, level });
    });
}

/// An update that brings nothing new is not stored, but looked at.
#[test]
#[ignore = "prints timings"]
fn cost_of_repeating() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    rig.send(&ana, ana.editor.add_blocks(150_000, "a"));
    let typed = ana.editor.type_in(5, true, "b");
    let deleted = ana.editor.delete_block(9);
    for update in [&typed, &deleted] {
        rig.send(&ana, update.clone());
    }
    rig.save_all();
    let bytes = rig.db.document().diff(&[0]).unwrap().len();
    assert_eq!(rig.why_closed(&ana), None);
    println!("150000 blocks, {bytes} bytes");
    for (what, update) in [("typed", typed), ("deleted", deleted)] {
        took(&format!("100 times what was {what}"), || {
            (0..100).for_each(|_| rig.send(&ana, update.clone()));
        });
    }
}
