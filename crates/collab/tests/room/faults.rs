//! When an update breaks the document, and when the log is not what the room thought.

use std::time::Duration;

use bytes::Bytes;
use zettel_api::{AccessLevel, EditRefusal, PageServerMessage};
use zettel_collab::{
    CloseReason, Entering, Have, Input, NoteChange, Output, Policy, ReloadReason, SaveResult,
    SettleNews,
};
use zettel_doc::engine::DocEngine as _;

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

/// Entries that this room did not know of have come before its own. Text that one of the two deletes and the
/// other has typed dies unseen, as it does when both are in one room.
#[test]
fn text_that_dies_unseen_in_a_conflict_is_put_back() {
    for is_typed_here in [true, false] {
        let mut rig = Rig::new();
        let ana = rig.join(1, 1);
        rig.send(&ana, ana.editor.add_block(0, "a", "first"));
        rig.send(&ana, ana.editor.add_block(1, "b", "second"));
        rig.save_all();
        let mut elsewhere = crate::support::editor::Editor::new(50);
        elsewhere.receive(&rig.db.document().diff(&[0]).unwrap());
        let here = &ana.editor;
        let (typed, deleted) = if is_typed_here {
            (here.type_in(0, true, " NEW"), elsewhere.delete_block(0))
        } else {
            (elsewhere.type_in(0, true, " NEW"), here.delete_block(0))
        };
        let (ours, theirs) = if is_typed_here {
            (typed, deleted)
        } else {
            (deleted, typed)
        };
        rig.send(&ana, ours);
        let batch = rig.freeze();
        let row = Row {
            data: theirs.into(),
            author: None,
            writer: rig.db.epoch,
        };
        rig.db.rows.insert(batch.first().get(), row);
        let result = rig.db.save(&batch, rig.db.epoch);
        rig.input(Input::Saved(batch.ended(result)));
        rig.save_all();
        let notes: Vec<_> = rig.db.notes.values().collect();
        assert_eq!(notes.len(), 1, "typed here: {is_typed_here}");
        assert_eq!(notes[0].text.text, " NEW");
        rig.wait(Duration::from_secs(11));
        rig.save_all();
        assert_eq!(rig.text(), [" NEW", "second"]);
        assert!(rig.db.notes.is_empty());
    }
}

/// The table has an entry that the room has not heard of, and somebody has read it. The room has nothing to save,
/// so it would never find out, and turn away everybody who comes.
#[test]
fn a_room_that_was_passed_reads_the_page_again() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    rig.send(&ana, ana.editor.add_block(0, "a", "Ana"));
    rig.save_all();
    let bob = passed(&mut rig, 2);
    for tab in [&ana, &bob] {
        assert_eq!(rig.why_closed(tab), Some(CloseReason::Restarting));
    }
    assert_eq!(rig.room.stored(), rig.db.point(2));
    let cleo = rig.join(3, 3);
    assert_eq!(cleo.editor.blocks().len(), 2);
}

/// The numbers of a batch that is out stay as they are, so the room waits until it has ended.
#[test]
fn a_room_that_was_passed_in_a_save_reads_the_page_again_after_it() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    rig.send(&ana, ana.editor.add_block(0, "a", "Ana"));
    let batch = rig.freeze();
    store_unheard(&mut rig, 1);
    let bob = passed(&mut rig, 2);
    assert_eq!(rig.why_closed(&bob), Some(CloseReason::Restarting));
    assert_eq!(rig.why_closed(&ana), None);
    rig.input(Input::Saved(batch.ended(SaveResult::Conflict)));
    rig.save_all();
    let cleo = rig.join(3, 3);
    assert_eq!(cleo.editor.blocks().len(), 3);
}

/// Stores an entry that the room does not know.
fn store_unheard(rig: &mut Rig, seq: u32) {
    let other = crate::support::editor::Editor::new(50 + u64::from(seq));
    let row = Row {
        data: other.add_block(0, "z", "somebody else").into(),
        author: None,
        writer: rig.db.epoch,
    };
    rig.db.rows.insert(seq, row);
}

/// Stores one, and lets somebody join who has it.
fn passed(rig: &mut Rig, seq: u32) -> Tab {
    store_unheard(rig, seq);
    let bob = Tab::new(2, 2);
    rig.reserve(&bob);
    let have = Have::Through(rig.db.point(seq));
    let (peer, level) = (bob.peer, AccessLevel::Edit);
    rig.input(Input::Enter(Entering { peer, level, have }));
    bob
}

/// What the room has noted or put back already is not noted again.
#[test]
fn a_conflict_brings_no_text_back_twice() {
    for is_there in [true, false] {
        let mut rig = Rig::new();
        let (ana, bob) = crate::unseen::apart(&mut rig);
        if !is_there {
            // So the server puts it back at once, in the same batch.
            rig.input(Input::Leave(ana.peer));
        }
        rig.send(&bob, bob.editor.move_block(0, 1));
        let batch = rig.freeze();
        rig.input(Input::Saved(batch.ended(SaveResult::Conflict)));
        rig.save_all();
        assert_eq!(rig.db.notes.len(), usize::from(is_there));
        rig.wait(Duration::from_secs(11));
        rig.save_all();
        assert_eq!(rig.text().concat().matches("UNSEEN").count(), 1);
    }
}

/// A room that has died saved a note of the end of the same text. No letter is put back for both.
#[test]
fn a_letter_that_two_notes_have_comes_back_once() {
    let mut rig = Rig::new();
    let (_ana, bob) = crate::unseen::apart(&mut rig);
    rig.send(&bob, bob.editor.move_block(0, 1));
    let batch = rig.freeze();
    let mut end = batch
        .notes()
        .find_map(|note| match note {
            NoteChange::Keep(note) => Some(note.clone()),
            NoteChange::Forget(_) => None,
        })
        .unwrap();
    end.text
        .take_out(std::slice::from_ref(&(0..end.key.clock + 3)));
    end.key.clock += 3;
    assert_eq!(end.text.text, "SEEN");
    rig.db.notes.insert(end.key, end);
    rig.input(Input::Saved(batch.ended(SaveResult::Conflict)));
    rig.save_all();
    rig.wait(Duration::from_secs(11));
    rig.save_all();
    assert_eq!(rig.text().concat().matches("SEEN").count(), 1);
    assert!(rig.db.notes.is_empty());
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
    rig.settled(SettleNews::Diverged);
    let mut said = rig.said.iter();
    assert!(said.any(|said| matches!(said, Output::Reload(ReloadReason::Diverged))));
    let update = ana.editor.type_in(0, true, "!");
    rig.send(&ana, update);
    assert_eq!(rig.room.state_vector_at(point), None);
    rig.save();
    assert_eq!(rig.text(), ["text!"]);
}

/// Ana's edit is stored and nobody knows yet. Carol types and closes her page, so only the room has her
/// text. Then a change by the server fails halfway, on a page that is nearly full.
#[test]
fn a_reload_of_a_full_page_loses_nothing() {
    let mut document = crate::support::config();
    document.limits.document_bytes = 700;
    let mut settings = crate::support::settings(Policy::default());
    settings.document = document;
    let mut rig: Rig = Rig::with_settings(Db::new(), settings);
    let ana = rig.join(1, 1);
    let carol = rig.join(2, 2);
    let update = ana.editor.add_block(0, "a", &"x".repeat(300));
    rig.send(&ana, update);
    let batch = rig.freeze();
    let result = rig.db.save(&batch, rig.db.epoch);
    let update = carol.editor.add_block(0, "c", "by Carol");
    rig.send(&carol, update);
    rig.input(Input::Leave(carol.peer));
    crate::edits::append_and_fail(&mut rig, 1);
    rig.input(Input::Saved(batch.ended(result)));
    rig.save_all();
    assert!(
        rig.text().contains(&"by Carol".to_owned()),
        "{:?}",
        rig.text()
    );
    assert_eq!(rig.why_closed(&ana), None);
}

/// A page as it would be loaded if this entry had never been.
fn without_last<E>(rig: &Rig<E>) -> zettel_collab::OpenBody {
    let mut body = rig.db.open_body();
    body.content.log.pop();
    body
}

/// It cannot happen as far as anybody knows. If it does, only what does not fit goes.
#[test]
fn an_entry_that_no_longer_fits_takes_nothing_else_along() {
    let mut rig = fragile();
    let ana = rig.join(1, 1);
    let bob = rig.join(2, 2);
    let mallory = rig.join(3, 3);
    let update = ana.editor.add_block(0, "a", "Ana");
    rig.send(&ana, update);
    rig.save();
    // One batch is out, and does not depend on what is missing below.
    let update = bob.editor.add_block(0, "b", "Bob");
    rig.send(&bob, update);
    let out = rig.freeze();
    let update = ana.editor.type_in(0, true, " and more");
    rig.send(&ana, update);
    let update = bob.editor.type_in(0, true, " too");
    rig.send(&bob, update);
    rig.answers = false;
    let bad = mallory.editor.add_block(0, "x", BOOM);
    rig.send(&mallory, bad);
    for id in [77, 78] {
        let body = without_last(&rig);
        let client = crate::support::client(id);
        rig.input(Input::Reloaded { body, client });
    }
    let left_out = |said: &Output| matches!(said, Output::Reload(ReloadReason::LeftOut(_)));
    assert_eq!(rig.said.iter().filter(|said| left_out(said)).count(), 1);
    assert_eq!(rig.why_closed(&bob), Some(CloseReason::Restarting));
    let result = rig.db.save(&out, rig.db.epoch);
    rig.input(Input::Saved(out.ended(result)));
    rig.save_all();
    let mut text = rig.text();
    text.sort_unstable();
    assert_eq!(text, ["Ana", "Bob too"]);
}

fn the_batch_that_is_out_does_not_fit(ends_first: bool) {
    let mut rig = fragile();
    let ana = rig.join(1, 1);
    let mallory = rig.join(2, 2);
    let update = ana.editor.add_block(0, "a", "one");
    rig.send(&ana, update);
    rig.save();
    let update = ana.editor.type_in(0, true, " two");
    rig.send(&ana, update);
    let out = rig.freeze();
    let update = ana.editor.type_in(0, true, " three");
    rig.send(&ana, update);
    crate::edits::append(&mut rig, 1, "by the server");
    rig.answers = false;
    let bad = mallory.editor.add_block(0, "x", BOOM);
    rig.send(&mallory, bad);
    let body = without_last(&rig);
    let client = crate::support::client(77);
    let result = rig.db.save(&out, rig.db.epoch);
    if ends_first {
        rig.input(Input::Saved(out.ended(result)));
        rig.answers = true;
        rig.input(Input::Reloaded { body, client });
    } else {
        rig.input(Input::Reloaded { body, client });
        assert!(rig.room.is_waiting() && rig.has_unsaved());
        rig.answers = true;
        rig.input(Input::Saved(out.ended(result)));
    }
    let late = |said: &Output| matches!(said, Output::Reload(ReloadReason::Late));
    assert!(rig.said.iter().any(late));
    rig.save_all();
    assert_eq!(rig.text(), ["one two three", "by the server"]);
    assert_eq!(rig.why_closed(&ana), None);
}

#[test]
fn when_the_batch_that_is_out_does_not_fit_the_room_waits_for_its_end() {
    the_batch_that_is_out_does_not_fit(false);
}

/// The page was still being loaded when the batch ended, so nobody knew that this was waited for.
#[test]
fn the_end_of_a_batch_is_heard_although_it_came_too_early() {
    the_batch_that_is_out_does_not_fit(true);
}

/// The first update under an id says whose the id is. If that is left out, the next one has to say it.
#[test]
fn an_id_gets_its_owner_although_its_first_update_is_left_out() {
    let mut rig = Rig::new();
    let bob = rig.join(2, 2);
    let update = bob.editor.add_block(0, "b", "Bob");
    rig.send(&bob, update);
    rig.save();
    let mut ana = rig.join(1, 1);
    rig.read(&mut ana);
    let update = ana.editor.type_in(0, true, "!");
    rig.send(&ana, update);
    let batch = rig.freeze();
    rig.answers = false;
    rig.input(Input::Saved(batch.ended(SaveResult::Conflict)));
    // What she typed into is not on the page that is loaded now.
    for id in [77, 78] {
        let body = without_last(&rig);
        let client = crate::support::client(id);
        rig.input(Input::Reloaded { body, client });
    }
    assert!(!rig.has_unsaved());
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "Ana");
    rig.send(&ana, update);
    rig.save();
    assert_eq!(rig.db.owners.get(&ana.id), Some(&account(1)));
}

#[test]
fn whoever_waits_for_an_edit_in_the_batch_that_is_out_is_told_the_end() {
    let mut rig = Rig::new();
    crate::edits::append(&mut rig, 1, "out");
    let _out = rig.freeze();
    crate::edits::append(&mut rig, 2, "waiting");
    rig.said.clear();
    rig.input(Input::End(CloseReason::Gone));
    let is_answer = |said: &&Output| matches!(said, Output::Answer { result: Err(_), .. });
    assert_eq!(rig.said.iter().filter(is_answer).count(), 2);
}
