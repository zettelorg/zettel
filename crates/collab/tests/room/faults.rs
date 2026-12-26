//! When an update breaks the document, and when the log is not what the room thought.

use std::time::Duration;

use bytes::Bytes;
use zettel_api::{AccessLevel, EditRefusal, PageServerMessage};
use zettel_collab::{CloseReason, Input, Output, Policy, ReloadReason, SaveResult, SettleNews};

use crate::support::account;
use crate::support::db::{Db, Row};
use crate::support::fragile::{BOOM, Fragile};
use crate::support::rig::{Rig, Tab, logs, messages, received};

fn fragile() -> Rig<Fragile> {
    Rig::open(Db::new(), Policy::default())
}

fn strikes<E>(rig: &Rig<E>) -> usize {
    rig.said
        .iter()
        .filter(|said| matches!(said, Output::Strike(_)))
        .count()
}

#[test]
fn a_fault_closes_only_the_sender_and_loses_nothing() {
    let mut rig = fragile();
    let mut ana = rig.join(1, 1);
    let mallory = rig.join(2, 2);
    let update = ana.editor.add_block(0, "a", "stored");
    rig.send(&ana, update);
    rig.save();
    let update = ana.editor.type_in(0, true, ", out");
    rig.send(&ana, update);
    let out = rig.freeze();
    let update = ana.editor.type_in(0, true, ", waiting");
    rig.send(&ana, update);

    let bad = mallory.editor.add_block(0, "x", BOOM);
    rig.send(&mallory, bad);
    let told = messages(&rig.take(mallory.peer));
    let (first, reason) = (1, EditRefusal::Invalid);
    assert_eq!(
        told.last(),
        Some(&PageServerMessage::Refused { first, reason })
    );
    assert_eq!(rig.closed, [(mallory.peer, CloseReason::Invalid)]);
    assert_eq!(strikes(&rig), 1);
    assert!(
        rig.said
            .iter()
            .any(|said| matches!(said, Output::Strike(who) if *who == account(2)))
    );

    let result = rig.db.save(&out, rig.db.epoch);
    rig.input(Input::Saved(out.ended(result)));
    rig.save_all();
    assert_eq!(rig.text(), ["stored, out, waiting"]);
    assert_eq!(received(&rig.read(&mut ana)), Some(3));
    // The document is whole again: it takes what builds on all of that.
    let update = ana.editor.type_in(0, true, "!");
    rig.send(&ana, update);
    rig.save();
    assert_eq!(rig.text(), ["stored, out, waiting!"]);
}

#[test]
fn what_comes_while_the_document_is_away_is_kept_in_order() {
    let mut rig = fragile();
    let ana = rig.join(1, 1);
    let mallory = rig.join(2, 2);
    let update = ana.editor.add_block(0, "a", "one");
    rig.send(&ana, update);
    let out = rig.freeze();
    rig.answers = false;
    let bad = mallory.editor.add_block(0, "x", BOOM);
    rig.send(&mallory, bad);
    assert!(rig.room.is_waiting());

    // The database read for the reload may be from before this commit. If the room took the news now,
    // the entry would be in neither.
    let old = rig.db.open_body();
    let result = rig.db.save(&out, rig.db.epoch);
    rig.input(Input::Saved(out.ended(result)));
    let update = ana.editor.type_in(0, true, " two");
    rig.send(&ana, update);
    let bob = Tab::new(3, 3);
    rig.reserve(&bob);
    rig.enter(&bob, AccessLevel::Edit);
    assert!(rig.room.slot().freeze(rig.now).is_none());
    rig.take(ana.peer);

    let client = crate::support::client(77);
    rig.input(Input::Reloaded { body: old, client });
    assert_eq!(received(&rig.take(ana.peer)), Some(1));
    rig.save_all();
    assert_eq!(rig.text(), ["one two"]);
    assert_eq!(messages(&rig.take(bob.peer)).len(), 1);
}

#[test]
fn every_fault_is_a_strike_against_whoever_sent_it() {
    let mut rig = fragile();
    for number in 1..=4 {
        let mallory = rig.join(number, 2);
        let bad = mallory.editor.add_block(0, "x", BOOM);
        rig.send(&mallory, bad);
        assert_eq!(strikes(&rig), usize::try_from(number).unwrap());
    }
    assert_eq!(rig.db.last(), 0);
}

#[test]
fn a_page_that_cannot_be_loaded_again_is_unreadable() {
    let mut rig = fragile();
    let ana = rig.join(1, 1);
    let mallory = rig.join(2, 2);
    rig.answers = false;
    let bad = mallory.editor.add_block(0, "x", BOOM);
    rig.send(&mallory, bad);
    let mut body = rig.db.open_body();
    body.content.snapshot = Some(Bytes::from_static(&[7; 7]));
    let client = crate::support::client(77);
    rig.input(Input::Reloaded { body, client });
    assert_eq!(rig.why_closed(&ana), Some(CloseReason::Unreadable));
    assert!(
        rig.said
            .iter()
            .any(|said| matches!(said, Output::Unreadable(_)))
    );
}

/// It cannot happen while the epoch does its work. If it does, nothing is overwritten and nothing is
/// lost.
#[test]
fn after_a_conflict_unsaved_edits_get_new_numbers() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "Ana");
    rig.send(&ana, update);
    let batch = rig.freeze();
    let update = ana.editor.type_in(0, true, "!");
    rig.send(&ana, update);

    let other = crate::support::editor::Editor::new(50);
    let row = Row {
        data: other.add_block(0, "z", "somebody else").into(),
        author: None,
        writer: rig.db.snapshot_writer,
    };
    rig.db.rows.insert(1, row);
    let result = rig.db.save(&batch, rig.db.epoch);
    assert_eq!(result, SaveResult::Conflict);
    rig.input(Input::Saved(batch.ended(result)));
    assert_eq!(rig.why_closed(&ana), Some(CloseReason::Restarting));
    assert!(
        logs(&rig.take(ana.peer)).is_empty(),
        "nothing was confirmed"
    );
    rig.save_all();
    assert_eq!(rig.db.last(), 3);
    let mut text = rig.text();
    text.sort_unstable();
    assert_eq!(text, ["Ana!", "somebody else"]);
    let point = rig.room.stored();
    assert!(rig.db.has_point(point));
}

/// The saver runs on its own. A batch that it took now would have numbers that are about to change.
#[test]
fn nothing_is_handed_out_while_the_numbers_are_open() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "Ana");
    rig.send(&ana, update);
    let batch = rig.freeze();
    rig.answers = false;
    rig.input(Input::Saved(batch.ended(SaveResult::Conflict)));
    assert!(rig.has_unsaved());
    assert!(rig.room.slot().freeze(rig.now).is_none());
    rig.answer_reload();
    rig.save();
    assert_eq!(rig.text(), ["Ana"]);
}

#[test]
fn a_document_that_is_not_what_is_stored_is_loaded_again() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "text");
    rig.send(&ana, update);
    rig.save();
    let point = rig.room.stored();
    let state = rig.room.state_vector_at(point).unwrap();
    let stored = zettel_doc::engine::DocEngine::state_vector(&rig.db.document()).unwrap();
    assert_eq!(state.as_bytes(), stored);
    rig.wait(Duration::from_secs(2));
    rig.input(Input::Settled(SettleNews::Diverged));
    let mut said = rig.said.iter();
    assert!(said.any(|said| matches!(said, Output::Reload(ReloadReason::Diverged))));
    let update = ana.editor.type_in(0, true, "!");
    rig.send(&ana, update);
    assert_eq!(rig.room.state_vector_at(point), None);
    rig.save();
    assert_eq!(rig.text(), ["text!"]);
}
