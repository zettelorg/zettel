//! What the worst inputs cost. Run by hand, in a release build:
//!
//! ```text
//! cargo nextest run --release -p zettel-collab --run-ignored only --no-capture cost
//! ```

use std::time::{Duration, Instant};

use zettel_api::AccessLevel;
use zettel_collab::Input;
use zettel_doc::engine::DocEngine;
use zettel_doc::engine::lib0::write_uint;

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

/// The bytes that delete one letter by its name.
fn delete_letter(client: u64, clock: u64) -> Vec<u8> {
    let mut update = vec![0, 1];
    for number in [client, 1, clock, 1] {
        write_uint(&mut update, number);
    }
    update
}

/// Letters go one by one from a long text that was lost: while nothing can be saved, and then after the
/// server has put it back on a page that is long itself.
#[test]
#[ignore = "prints timings"]
fn cost_of_letters_of_a_lost_text() {
    for (long, others) in [(7 << 20, 0), (1_000_000, 9 << 19)] {
        let mut rig = Rig::new();
        let ana = rig.join(1, 1);
        rig.send(&ana, ana.editor.add_block(0, "a", ""));
        rig.send(&ana, ana.editor.add_block(1, "b", &"b".repeat(others)));
        rig.save_all();
        let mut mallory = rig.join(2, 66);
        rig.read(&mut mallory);
        rig.send(&ana, ana.editor.type_in(0, true, &"a".repeat(long)));
        rig.save_all();
        rig.send(&mallory, mallory.editor.delete_block(0));
        rig.save_all();
        let first = rig.db.notes.values().next().unwrap().text.clock();
        if others > 0 {
            rig.input(Input::Leave(ana.peer));
            rig.save_all();
        }
        let before = rig.room.held();
        println!("{long} bytes lost, {others} others, held {before}");
        took("300 letters go", || {
            for letter in 0..300 {
                rig.send(&mallory, delete_letter(1, first + 2 * letter));
            }
        });
        assert_eq!(rig.why_closed(&mallory), None);
        println!(
            "  held {} more, unsaved {:?}",
            rig.room.held() - before,
            rig.room.slot().unsaved()
        );
        took("they are saved", || rig.save_all());
    }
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
