//! Text that somebody deletes without having seen it.

use std::time::Duration;

use zettel_api::{AccessLevel, EditRefusal, PageServerMessage};
use zettel_collab::{CloseReason, Input, Output, Policy};
use zettel_doc::engine::{DocEngine, Node};

use crate::support::db::Db;
use crate::support::rig::{Rig, Tab, logs, messages, received};
use crate::support::{config, settings};

const SECOND: Duration = Duration::from_secs(1);

/// Ana and Bob have the same page with two blocks. She types into the first, which is stored, and he
/// does not see it.
fn apart(rig: &mut Rig) -> (Tab, Tab) {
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
fn page(rig: &Rig) -> Vec<(String, String)> {
    let tree = rig.db.document().tree().unwrap();
    let id = |node: &Node| match node {
        Node::Element(element) => element.attributes["id"].as_text().unwrap().to_owned(),
        Node::Text(_) | Node::Foreign => panic!("a block"),
    };
    let ids = tree.children.iter().map(id);
    ids.zip(rig.text()).collect()
}

fn texts(rig: &Rig) -> Vec<String> {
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

#[test]
fn the_editor_of_whoever_wrote_it_goes_first() {
    let mut rig = Rig::new();
    let (mut ana, bob) = apart(&mut rig);
    let update = bob.editor.move_block(0, 1);
    rig.send(&bob, update);
    rig.save();
    // The note is stored with the edit, so that a crash now loses nothing.
    assert_eq!(rig.db.notes.len(), 1);
    assert_eq!(texts(&rig), ["second", "first"]);
    rig.read(&mut ana);
    rig.wait(5 * SECOND);
    let update = ana.editor.type_in(1, true, " UNSEEN");
    rig.send(&ana, update);
    rig.save();
    assert!(rig.db.notes.is_empty());
    rig.wait(20 * SECOND);
    assert_eq!(texts(&rig), ["second", "first UNSEEN"]);
}

#[test]
fn an_old_update_that_is_repeated_is_no_rescue() {
    let mut rig = Rig::new();
    let (ana, bob) = apart(&mut rig);
    let old = rig.db.rows[&3].data.to_vec();
    let update = bob.editor.move_block(0, 1);
    rig.send(&bob, update);
    rig.send(&ana, old);
    rig.save();
    assert_eq!(rig.db.notes.len(), 1);
    rig.wait(10 * SECOND);
    rig.save();
    assert!(rig.db.notes.is_empty());
    assert_eq!(texts(&rig), ["second", "first", " UNSEEN"]);
}

#[test]
fn old_text_beside_new_text_is_no_rescue_either() {
    let mut rig = Rig::new();
    let (ana, bob) = apart(&mut rig);
    let old = rig.db.rows[&3].data.to_vec();
    let update = bob.editor.move_block(0, 1);
    rig.send(&bob, update);
    let new = ana.editor.type_in(1, true, " new");
    let both = y_octo::merge_updates_v1([old, new]).unwrap();
    rig.send(&ana, both.encode_v1().unwrap());
    rig.save();
    assert_eq!(rig.db.notes.len(), 1);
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

#[test]
fn everything_waits_while_the_text_is_looked_up() {
    let mut rig = Rig::new();
    let (ana, bob) = apart(&mut rig);
    rig.input(Input::Leave(ana.peer));
    rig.answers = false;
    let update = bob.editor.move_block(0, 1);
    rig.send(&bob, update);
    let update = bob.editor.type_in(1, true, "!");
    rig.send(&bob, update);
    assert!(rig.room.is_waiting() && !rig.has_unsaved());
    let Some(Output::FindUnseen(question)) = rig.said.pop() else {
        panic!("{:?}", rig.said)
    };
    let found = question.answer(&rig.db.content());
    rig.input(Input::UnseenFound(found));
    rig.save_all();
    assert_eq!(received(&rig.take(bob.peer)), Some(2));
    assert_eq!(texts(&rig), ["second", "first!", " UNSEEN"]);
}
