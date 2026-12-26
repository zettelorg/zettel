//! Text that somebody deletes without having seen it.

use std::ops::Range;
use std::time::Duration;

use zettel_api::{AccessLevel, EditRefusal, PageServerMessage};
use zettel_collab::{CloseReason, Input, Output, PeerId, Policy, SaveResult};
use zettel_doc::engine::lib0::write_uint;
use zettel_doc::engine::{DocEngine, Node};

use crate::support::db::Db;
use crate::support::rig::{Rig, Tab, logs, messages, received};
use crate::support::{config, settings};

pub(crate) const SECOND: Duration = Duration::from_secs(1);

/// Ana and Bob have the same page with two blocks. She types into the first, which is stored, and he
/// does not see it.
pub(crate) fn apart(rig: &mut Rig) -> (Tab, Tab) {
    let mut ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "first");
    rig.send(&ana, update);
    let update = ana.editor.add_block(1, "b", "second");
    rig.send(&ana, update);
    rig.save_all();
    let mut bob = rig.join(2, 2);
    rig.read(&mut bob);
    let update = ana.editor.type_in(0, true, " UNSEEN");
    rig.send(&ana, update);
    rig.save_all();
    rig.read(&mut ana);
    (ana, bob)
}

/// The ids of the blocks on the page, and the texts.
pub(crate) fn page(rig: &Rig) -> Vec<(String, String)> {
    let tree = rig.db.document().tree().unwrap();
    let id = |node: &Node| match node {
        Node::Element(element) => element.attributes["id"].as_text().unwrap().to_owned(),
        Node::Text(_) | Node::Foreign => panic!("a block"),
    };
    let ids = tree.children.iter().map(id);
    ids.zip(rig.text()).collect()
}

pub(crate) fn texts(rig: &Rig) -> Vec<String> {
    page(rig).into_iter().map(|(_, text)| text).collect()
}

#[test]
fn offline_move_author_reloaded() {
    let mut rig = Rig::new();
    let (ana, bob) = apart(&mut rig);
    // Ana sees "Saved", and loads the page again, under another id.
    rig.input(Input::Leave(ana.peer));
    let ana = rig.join(3, 1);
    let update = bob.editor.move_block(0, 1);
    rig.send(&bob, update);
    assert_eq!(rig.freeze().rows().count(), 2, "both in one transaction");
    rig.input(Input::Leave(ana.peer));
}

#[test]
fn text_of_somebody_who_has_gone_is_put_back_at_once() {
    let mut rig = Rig::new();
    let (ana, bob) = apart(&mut rig);
    rig.input(Input::Leave(ana.peer));
    let cleo = rig.join(3, 3);
    let update = bob.editor.move_block(0, 1);
    rig.send(&bob, update);
    rig.save();
    assert!(!rig.has_unsaved());
    let frames = rig.take(cleo.peer);
    assert_eq!(
        (logs(&frames).len(), logs(&frames)[0].entries.len()),
        (1, 2)
    );
    // Bob gets what the server wrote, and not his own.
    let frames = rig.take(bob.peer);
    let log = logs(&frames).pop().unwrap().clone();
    assert_eq!((log.received, log.entries.len()), (1, 1));
    // After the copy of the block that it was in.
    let page = page(&rig);
    let ids: Vec<_> = page.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!((ids[0], ids[1]), ("b", "a"));
    assert!(ids[2].starts_with("r1-"), "{ids:?}");
    assert_eq!(texts(&rig), ["second", "first", " UNSEEN"]);
    let paid =
        |said: &Output| matches!(said, Output::PutBack { account, .. } if account.0.as_u128() == 2);
    assert!(rig.said.iter().any(paid));
    assert!(rig.db.notes.is_empty());
}

/// The clocks that " UNSEEN" had when Ana typed it.
pub(crate) fn unseen(rig: &Rig) -> Vec<Range<u64>> {
    let notes: Vec<_> = rig.db.notes.values().collect();
    assert_eq!(notes.len(), 1);
    notes[0].text.clocks.clone()
}

pub(crate) fn one(range: Range<u64>) -> Vec<Range<u64>> {
    std::iter::once(range).collect()
}

/// Bob has moved the block, and the note is stored.
pub(crate) fn with_note() -> (Rig, Tab, Tab) {
    let mut rig = Rig::new();
    let (mut ana, bob) = apart(&mut rig);
    let update = bob.editor.move_block(0, 1);
    rig.send(&bob, update);
    rig.save();
    // Stored with the edit, so that a crash now loses nothing.
    assert_eq!(rig.db.notes.len(), 1);
    assert_eq!(texts(&rig), ["second", "first"]);
    // From now on, the page is read whenever somebody types or leaves.
    assert!(rig.room.is_costly(&Input::Leave(ana.peer)) && rig.room.is_costly(&Input::Deadline));
    rig.read(&mut ana);
    (rig, ana, bob)
}

/// Ana's editor as it was before the move, on a new socket that has heard of nothing since.
pub(crate) fn before_the_move(rig: &mut Rig) -> Tab {
    let mut old = Tab::new(1, 1);
    for seq in 1..=3 {
        old.editor.receive(&rig.db.rows[&seq].data);
    }
    old.peer = PeerId(50);
    rig.reserve(&old);
    rig.enter(&old, AccessLevel::Edit);
    old
}

/// Sends several updates of one editor as one.
pub(crate) fn send_merged(rig: &mut Rig, tab: &Tab, updates: Vec<Vec<u8>>) {
    let merged = y_octo::merge_updates_v1(updates).unwrap();
    rig.send(tab, merged.encode_v1().unwrap());
}

/// Lets the ten seconds pass, and gives what is on the page then.
pub(crate) fn in_the_end(rig: &mut Rig) -> Vec<String> {
    rig.save_all();
    rig.wait(11 * SECOND);
    rig.save_all();
    assert!(rig.db.notes.is_empty());
    texts(rig)
}

#[test]
fn what_its_author_has_deleted_meanwhile_does_not_come_back() {
    // Ana deletes her word before she hears of the move: all of it, or a part.
    for (from, left) in [(5, None), (8, Some(" UN"))] {
        let mut rig = Rig::new();
        let (mut ana, bob) = apart(&mut rig);
        let update = bob.editor.move_block(0, 1);
        rig.send(&bob, update);
        rig.save();
        let update = ana.editor.erase_in(0, from, 12 - from);
        rig.send(&ana, update);
        rig.save();
        let mut notes = rig.db.notes.values();
        assert_eq!(notes.next().map(|note| note.text.text.as_str()), left);
        // The entry is stored although the document had all of it.
        assert_eq!(rig.db.last(), 5);
        assert_eq!(received(&rig.read(&mut ana)), Some(4));
        rig.wait(10 * SECOND);
        rig.save_all();
        assert_eq!(texts(&rig).get(2).map(String::as_str), left);
    }
}

#[test]
fn what_was_put_back_goes_again_when_its_author_had_deleted_it() {
    for (from, left) in [(5, None), (8, Some(" UN"))] {
        let (mut rig, _, _) = with_note();
        rig.wait(10 * SECOND);
        rig.save();
        assert_eq!(texts(&rig), ["second", "first", " UNSEEN"]);
        let old = before_the_move(&mut rig);
        let update = old.editor.erase_in(0, from, 12 - from);
        rig.send(&old, update);
        rig.save();
        assert_eq!(texts(&rig).get(2).map(String::as_str), left);
        assert_eq!(texts(&rig)[..2], ["second", "first"]);
    }
}

/// The server has put Ana's text back, and her page has not heard of it. She undoes and does it again:
/// the old letters are deleted by name, and the same words are there once more, in a block that her
/// page names as the server did. Only the letters that the server wrote may go.
#[test]
fn of_two_blocks_with_one_name_only_the_servers_is_corrected() {
    for index in [0, 2] {
        let (mut rig, ana, _) = with_note();
        let clocks = unseen(&rig);
        rig.wait(10 * SECOND);
        rig.save();
        let name = page(&rig)[2].0.clone();
        let mut deletion = vec![0, 1];
        write_uint(&mut deletion, ana.id.get());
        deletion.push(1);
        write_uint(&mut deletion, clocks[0].start);
        write_uint(&mut deletion, clocks[0].end - clocks[0].start);
        let again = ana.editor.add_block(index, &name, " UNSEEN");
        rig.rescue(&ana, clocks);
        send_merged(&mut rig, &ana, vec![deletion, again]);
        rig.save_all();
        assert_eq!(rig.why_closed(&ana), None);
        // She goes on in her block.
        let update = ana.editor.type_in(index, true, "!");
        rig.send(&ana, update);
        let mut expected = vec!["second", "first"];
        expected.insert(index, " UNSEEN!");
        assert_eq!(in_the_end(&mut rig), expected);
    }
}

/// Bob has typed into the block that the server had made, before Ana's deletion was heard of. Only her
/// letters go, wherever his are.
#[test]
fn what_others_have_added_to_it_stays() {
    let cases = [
        (0, "Bob", 5, "Bob!"),
        (7, " Bob", 5, " Bob!"),
        (3, "Bob", 5, "Bob!"),
        // Of " UNSEEN" she has deleted "SEEN".
        (3, "Bob", 8, " UNBob!"),
        (5, "Bob", 8, " UNBob!"),
        // One of the two spaces is his.
        (0, "Bob ", 5, "Bob !"),
    ];
    for (offset, typed, from, left) in cases {
        let (mut rig, _, mut bob) = with_note();
        rig.wait(10 * SECOND);
        rig.save();
        rig.read(&mut bob);
        let update = bob.editor.type_at(2, offset, typed);
        rig.send(&bob, update);
        rig.save();
        let old = before_the_move(&mut rig);
        let update = old.editor.erase_in(0, from, 12 - from);
        rig.send(&old, update);
        // He types on in the same moment, right behind his word.
        let update = bob.editor.type_at(2, offset + typed.len() as u64, "!");
        rig.send(&bob, update);
        rig.save_all();
        assert_eq!(texts(&rig), ["second", "first", left]);
    }
}

#[test]
fn the_server_takes_over_when_the_editor_cannot() {
    let ways: [fn(&mut Rig, &Tab); 4] = [
        |rig, _| rig.wait(10 * SECOND),
        |rig, ana| rig.input(Input::Leave(ana.peer)),
        |rig, ana| {
            let (peer, level) = (ana.peer, AccessLevel::View);
            rig.input(Input::Level { peer, level });
        },
        |rig, _| rig.input(Input::Stop),
    ];
    for way in ways {
        let mut rig = Rig::new();
        let (ana, bob) = apart(&mut rig);
        let update = bob.editor.move_block(0, 1);
        rig.send(&bob, update);
        rig.save();
        rig.wait(9 * SECOND);
        assert!(!rig.has_unsaved());
        way(&mut rig, &ana);
        rig.save();
        assert!(rig.db.notes.is_empty());
        assert_eq!(texts(&rig), ["second", "first", " UNSEEN"]);
    }
}

#[test]
fn a_crash_with_an_open_note_loses_nothing() {
    let mut rig = Rig::new();
    let (_, bob) = apart(&mut rig);
    let update = bob.editor.move_block(0, 1);
    rig.send(&bob, update);
    rig.save();
    let mut rig = Rig::with(rig.db, Policy::default());
    rig.wait(9 * SECOND);
    assert!(!rig.has_unsaved(), "the editor has ten seconds again");
    rig.wait(SECOND);
    rig.save();
    assert_eq!(texts(&rig), ["second", "first", " UNSEEN"]);
    assert!(rig.db.notes.is_empty());
}

#[test]
fn text_for_a_block_that_is_gone_is_not_lost() {
    let mut rig = Rig::new();
    let (mut ana, bob) = apart(&mut rig);
    rig.read(&mut ana);
    let update = bob.editor.delete_block(1);
    rig.send(&bob, update);
    rig.save();
    // She has not heard of it, and types on in that block.
    let update = ana.editor.type_in(1, true, " AND MORE");
    rig.send(&ana, update);
    rig.input(Input::Leave(ana.peer));
    rig.save_all();
    assert_eq!(texts(&rig), ["first UNSEEN", " AND MORE"]);
}

#[test]
fn text_for_a_block_that_is_gone_does_not_settle_its_own_note() {
    let mut rig = Rig::new();
    let (ana, bob) = apart(&mut rig);
    let update = bob.editor.delete_block(1);
    rig.send(&bob, update);
    rig.save();
    for note in 1..=2 {
        // The same words twice, and both are somebody's work.
        let update = ana.editor.type_in(1, true, " again");
        rig.send(&ana, update);
        rig.save();
        assert_eq!(rig.db.notes.len(), note);
    }
    rig.wait(10 * SECOND);
    rig.save();
    assert_eq!(texts(&rig), ["first UNSEEN", " again", " again"]);
}

#[test]
fn what_somebody_deletes_knowingly_stays_deleted() {
    let mut rig = Rig::new();
    let (ana, mut bob) = apart(&mut rig);
    rig.read(&mut bob);
    let update = bob.editor.delete_block(0);
    rig.send(&bob, update);
    rig.input(Input::Leave(ana.peer));
    rig.save_all();
    rig.wait(20 * SECOND);
    assert_eq!(texts(&rig), ["second"]);
}

#[test]
fn without_room_for_the_text_it_is_not_deleted() {
    let mut document = config();
    document.limits.document_bytes = 420;
    let mut settings = settings(Policy::default());
    settings.document = document;
    let mut rig: Rig = Rig::with_settings(Db::new(), settings);
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "first");
    rig.send(&ana, update);
    rig.save();
    let bob = rig.join(2, 2);
    let update = ana.editor.type_in(0, true, &"u".repeat(250));
    rig.send(&ana, update);
    rig.save();
    rig.input(Input::Leave(ana.peer));
    let update = bob.editor.delete_block(0);
    rig.send(&bob, update);
    let (first, reason) = (1, EditRefusal::DocumentFull);
    let told = messages(&rig.take(bob.peer));
    assert_eq!(
        told.last(),
        Some(&PageServerMessage::Refused { first, reason })
    );
    assert_eq!(rig.why_closed(&bob), Some(CloseReason::TooLarge));
    assert!(!rig.has_unsaved());
    let cleo = rig.join(3, 3);
    assert!(cleo.editor.text().ends_with('u'));
}

#[test]
fn a_page_does_not_start_over_while_a_note_is_open() {
    let policy = Policy {
        many_clients: 1,
        too_many_clients: 2,
        ..Policy::default()
    };
    let mut rig = Rig::with(Db::new(), policy);
    let (ana, bob) = apart(&mut rig);
    let update = bob.editor.move_block(0, 1);
    rig.send(&bob, update);
    rig.save();
    rig.take(ana.peer);
    rig.wait(9 * SECOND);
    assert!(messages(&rig.take(ana.peer)).is_empty());
    rig.wait(SECOND);
    rig.save();
    rig.wait(3 * SECOND);
    assert!(
        rig.said
            .iter()
            .any(|said| matches!(said, Output::StartOver { .. }))
    );
}

/// Everybody hears of an edit only after its commit, and that can take a while.
#[test]
fn the_ten_seconds_begin_when_the_edit_is_stored() {
    let mut rig = Rig::new();
    let (mut ana, bob) = apart(&mut rig);
    let update = bob.editor.move_block(0, 1);
    rig.send(&bob, update);
    let batch = rig.freeze();
    rig.wait(25 * SECOND);
    let result = rig.db.save(&batch, rig.db.epoch);
    rig.input(Input::Saved(batch.ended(result)));
    assert!(!rig.has_unsaved(), "she has just heard of it");
    rig.read(&mut ana);
    let clocks = unseen(&rig);
    rig.rescue(&ana, clocks);
    let update = ana.editor.type_in(1, true, " UNSEEN");
    rig.send(&ana, update);
    assert_eq!(in_the_end(&mut rig), ["second", "first UNSEEN"]);
}

/// A table with so many cells, of somebody who has gone, and a few bytes that delete it.
fn table_of_the_absent(cells: usize) -> (Rig, Tab, Vec<u8>) {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let update = ana.editor.add_table(cells);
    rig.send(&ana, update);
    rig.save();
    rig.input(Input::Leave(ana.peer));
    let mut mallory = rig.join(2, 66);
    rig.read(&mut mallory);
    let update = mallory.editor.kill_without_naming(0);
    assert!(update.len() < 10);
    (rig, mallory, update)
}

#[test]
fn many_texts_from_one_place_come_back_with_one_edit() {
    let (mut rig, mallory, update) = table_of_the_absent(1_000);
    rig.send(&mallory, update);
    rig.save();
    assert!(!rig.has_unsaved());
    assert_eq!(
        rig.db.last(),
        3,
        "the deletion, and one entry for all of it"
    );
    assert_eq!(texts(&rig).len(), 1_000);
}

#[test]
fn nobody_deletes_more_unseen_than_can_be_put_back() {
    let (mut rig, mallory, update) = table_of_the_absent(1_001);
    let bob = rig.join(3, 3);
    rig.send(&mallory, update);
    assert_eq!(rig.why_closed(&mallory), Some(CloseReason::TooLarge));
    let strike = |said: &Output| matches!(said, Output::Strike(who) if who.0.as_u128() == 66);
    assert!(rig.said.iter().any(strike));
    assert!(!rig.has_unsaved());
    assert_eq!(rig.why_closed(&bob), None);
    // The page is as it was, and goes on.
    let update = bob.editor.add_block(0, "b", "by Bob");
    rig.send(&bob, update);
    rig.save();
    assert_eq!(rig.db.document().tree().unwrap().children.len(), 2);
}

/// A page with room for one more word, and a text on it that nobody can put back.
fn full_page() -> (Rig, Tab) {
    let mut document = config();
    document.limits.document_bytes = 900;
    let mut settings = settings(Policy::default());
    settings.document = document;
    let mut rig: Rig = Rig::with_settings(Db::new(), settings);
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "first");
    rig.send(&ana, update);
    rig.save();
    let mut bob = rig.join(2, 2);
    rig.read(&mut bob);
    let update = ana.editor.type_in(0, true, &"u".repeat(300));
    rig.send(&ana, update);
    rig.save();
    let update = bob.editor.delete_block(0);
    rig.send(&bob, update);
    let update = bob.editor.add_block(0, "b", &"b".repeat(330));
    rig.send(&bob, update);
    rig.save_all();
    assert_eq!(rig.db.notes.len(), 1);
    (rig, bob)
}

#[test]
fn text_without_room_stays_in_the_database_and_blocks_nothing() {
    let (mut rig, bob) = full_page();
    rig.input(Input::Leave(bob.peer));
    rig.wait(11 * SECOND);
    assert_eq!(rig.db.notes.len(), 1, "there is no room for it");
    assert!(!rig.has_unsaved());
    // The room can go, or stop.
    let mut other = rig.db.clone();
    rig.input(Input::Stop);
    let over = |said: &Output| matches!(said, Output::Over(CloseReason::Stopping));
    assert!(rig.said.iter().any(over));

    // When there is room again, the text comes back.
    other.compact();
    let mut rig = Rig::with(other, Policy::default());
    assert_eq!(in_the_end(&mut rig), ["u".repeat(300), "b".repeat(330)]);
}

/// The room tries again as long as it is open.
#[test]
fn text_that_could_not_be_put_back_is_not_forgotten() {
    let (mut rig, bob) = full_page();
    rig.wait(25 * SECOND);
    assert_eq!(rig.db.notes.len(), 1);
    let index = bob.editor.blocks().iter().position(|block| block.id == "b");
    let update = bob.editor.delete_block(index.unwrap());
    rig.send(&bob, update);
    assert_eq!(in_the_end(&mut rig), ["u".repeat(300)]);
}

#[test]
fn a_note_that_waits_to_be_saved_survives_a_conflict() {
    let mut rig = Rig::new();
    let (ana, bob) = apart(&mut rig);
    let update = bob.editor.move_block(0, 1);
    rig.send(&bob, update);
    let batch = rig.freeze();
    // The numbers are gone, and everything goes again under new ones.
    rig.input(Input::Saved(batch.ended(SaveResult::Conflict)));
    assert_eq!(rig.why_closed(&ana), Some(CloseReason::Restarting));
    assert!(rig.db.notes.is_empty());
    rig.save();
    assert_eq!(rig.db.notes.len(), 1);
    assert_eq!(in_the_end(&mut rig), ["second", "first", " UNSEEN"]);
}

#[test]
fn what_was_put_back_is_remembered_up_to_a_limit() {
    let policy = Policy {
        put_back_bytes: 3,
        ..Policy::default()
    };
    let mut rig = Rig::with(Db::new(), policy);
    let (ana, bob) = apart(&mut rig);
    let update = bob.editor.move_block(0, 1);
    rig.send(&bob, update);
    rig.input(Input::Leave(ana.peer));
    rig.save_all();
    let old = before_the_move(&mut rig);
    let update = old.editor.erase_in(0, 5, 7);
    rig.send(&old, update);
    // A word too many, and no memory without an end.
    assert_eq!(in_the_end(&mut rig), ["second", "first", " UNSEEN"]);
}
