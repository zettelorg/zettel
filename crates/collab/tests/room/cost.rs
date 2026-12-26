//! What the worst inputs cost. Run by hand, in a release build:
//!
//! ```text
//! cargo nextest run --release -p zettel-collab --run-ignored only --no-capture cost
//! ```

use std::time::{Duration, Instant};

use zettel_api::AccessLevel;
use zettel_collab::Input;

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
    println!("  unsaved: {} bytes", slot.unsaved_bytes());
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
    for cells in [1_000, 8_000, 32_000] {
        kill_a_table(cells);
    }
}

#[test]
#[ignore = "prints timings"]
fn cost_of_notes() {
    let (mut rig, ana) = with_notes(1_000, 20_000);
    let update = ana.editor.type_in(5_000, true, "a");
    took("one letter", || rig.send(&ana, update));
    let (peer, level) = (ana.peer, AccessLevel::View);
    took("the notes go to the server", || {
        rig.input(Input::Level { peer, level });
    });
}
