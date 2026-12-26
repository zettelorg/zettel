//! What somebody does who wants to break the page, or the server.

use zettel_collab::frames::{ClientFrame, Rescue};
use zettel_doc::engine::DocEngine;
use zettel_doc::engine::lib0::write_uint;

use super::steps::Attack;
use super::world::{Checked, World};
use crate::support::editor::Editor;
use crate::support::fragile::BOOM;

/// Letters of a long text. Enough that a copy of one stands out from everything else.
const LONG: usize = 20_000;

pub(super) fn attack(world: &mut World, attack: Attack, at: usize) -> Checked {
    match attack {
        Attack::Garbage
        | Attack::Forged
        | Attack::Trap
        | Attack::Kill
        | Attack::Break
        | Attack::StolenId => one_update(world, attack, at),
        Attack::Nibble => nibble(world, at),
        Attack::Large => large(world),
        Attack::Crowd => world.crowd(1 + at % 4),
        Attack::Claim => claim(world, at),
    }
}

/// Deletes one letter by name, of a text that was lost at some time.
fn nibble(world: &mut World, at: usize) -> Checked {
    let notes = world.db.notes.values().map(|note| note.text.clone());
    let new: Vec<_> = notes.filter(|text| !world.lost.contains(text)).collect();
    world.lost.extend(new);
    let count = world.lost.len().max(1);
    let Some(text) = world.lost.get(at % count).cloned() else {
        return Ok(());
    };
    // Whoever deletes something by its name has decided so.
    let typed = world.oracle.typed.iter();
    let words: Vec<_> = typed
        .filter(|word| text.text.contains(*word))
        .cloned()
        .collect();
    world.oracle.deleted.extend(words);
    let clocks = text.clocks.iter().cloned().flatten();
    let clocks: Vec<_> = clocks.collect();
    let clock = clocks[at * 7_919 % clocks.len()];
    let mut update = vec![0, 1];
    for number in [text.client.get(), 1, clock, 1] {
        write_uint(&mut update, number);
    }
    world.count("nibbles");
    let id = world.fresh_client();
    world.attack(id, update)
}

fn large(world: &mut World) -> Checked {
    let id = world.fresh_client();
    let editor = Editor::new(id);
    let text = "l".repeat(LONG);
    let update = editor.add_block(0, "large", &text);
    world.attack(id, update)?;
    let killer = world.fresh_client();
    world.attack(killer, editor.kill_without_naming(0))?;
    world.save()
}

fn claim(world: &mut World, at: usize) -> Checked {
    let ranges = (0..1_000).map(|index| 3 * index..3 * index + 1 + at as u64 % 2);
    let rescue = Rescue::new(ranges.collect()).unwrap();
    let id = world.fresh_client();
    world.attack_with(id, ClientFrame::Rescue(rescue))
}

fn one_update(world: &mut World, attack: Attack, at: usize) -> Checked {
    let id = world.fresh_client();
    let mut editor = Editor::new(id);
    let everything = world.db.document().diff(&[0]).unwrap();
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
        Attack::Nibble | Attack::Large | Attack::Crowd | Attack::Claim => return Ok(()),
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
