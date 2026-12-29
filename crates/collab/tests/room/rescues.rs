//! Text that its author's own page puts back, and how the room knows.

use std::ops::Range;

use zettel_api::AccessLevel;
use zettel_collab::frames::ClientFrame;
use zettel_collab::{Input, OriginalUpdate, SaveResult};

use crate::support::client;
use crate::support::rig::{Rig, Tab};
use crate::unseen::{SECOND, apart, in_the_end, one, page, send_merged, texts, unseen, with_note};

#[test]
fn the_editor_of_whoever_wrote_it_goes_first() {
    let (mut rig, ana, _) = with_note();
    rig.wait(5 * SECOND);
    let clocks = unseen(&rig);
    rig.rescue(&ana, clocks);
    let update = ana.editor.type_in(1, true, " UNSEEN");
    rig.send(&ana, update);
    // The note goes with the commit of that update.
    assert_eq!(rig.db.notes.len(), 1);
    rig.save();
    assert!(rig.db.notes.is_empty());
    rig.wait(20 * SECOND);
    assert_eq!(texts(&rig), ["second", "first UNSEEN"]);
}

/// Yjs keeps formatted text in pieces. An editor puts it back with its formatting.
#[test]
fn a_rescue_may_be_formatted() {
    let (mut rig, mut ana, _) = with_note();
    let clocks = unseen(&rig);
    let parts = [(" UN", true), ("SEEN", false)];
    let update = ana.editor.type_formatted(1, &parts);
    rig.rescue(&ana, clocks);
    rig.send(&ana, update);
    rig.save();
    assert!(rig.db.notes.is_empty());
    rig.read(&mut ana);
    assert_eq!(texts(&rig), ["second", "first UNSEEN"]);
}

#[test]
fn the_same_letters_typed_for_another_reason_are_no_rescue() {
    let (mut rig, ana, _) = with_note();
    // In another block, and even in the copy of the very block that it was in.
    for block in [0, 1] {
        let update = ana.editor.type_in(block, true, " UNSEEN UNSEEN");
        rig.send(&ana, update);
        rig.save();
        assert_eq!(rig.db.notes.len(), 1);
    }
    rig.wait(10 * SECOND);
    rig.save();
    assert_eq!(texts(&rig).last().unwrap(), " UNSEEN");
}

/// Two blocks can have one name, and anybody can give one. So a name says nothing, not even with the
/// text: only the browser that puts it back can say so.
#[test]
fn a_block_that_is_named_after_the_text_and_has_it_is_no_rescue() {
    let (mut rig, ana, _) = with_note();
    let name = format!("r1-{}", unseen(&rig)[0].start);
    let update = ana.editor.add_block(0, &name, " UNSEEN");
    rig.send(&ana, update);
    rig.save();
    assert_eq!(rig.db.notes.len(), 1);
    rig.wait(20 * SECOND);
    rig.save_all();
    assert_eq!(texts(&rig), [" UNSEEN", "second", "first", " UNSEEN"]);
}

#[test]
fn a_block_with_the_name_and_without_the_text_does_not_stand_in_the_way() {
    let (mut rig, ana, _) = with_note();
    let name = format!("r1-{}", unseen(&rig)[0].start);
    let update = ana.editor.add_block(0, &name, "something else");
    rig.send(&ana, update);
    rig.wait(10 * SECOND);
    rig.save_all();
    let expected = (format!("{name}.1"), " UNSEEN".to_owned());
    assert_eq!(page(&rig).last(), Some(&expected));
}

#[test]
fn a_claim_counts_only_with_the_text_and_only_for_the_next_update() {
    type Claim = fn(&[Range<u64>]) -> Vec<Range<u64>>;
    let whole: Claim = |all| all.to_vec();
    let part: Claim = |all| one(all[0].start..all[0].end - 1);
    let elsewhere: Claim = |_| one(9_000_000..9_000_009);
    let cases = [
        (whole, " UNSEEN", true),
        (whole, " UNSE", false),
        (whole, "", false),
        (part, " UNSEEN", false),
        (elsewhere, " UNSEEN", false),
    ];
    for (claim, typed, is_rescue) in cases {
        let (mut rig, ana, _) = with_note();
        let clocks = claim(&unseen(&rig));
        rig.rescue(&ana, clocks);
        let update = ana.editor.type_in(0, true, &format!("x{typed}"));
        rig.send(&ana, update);
        // The claim is used up.
        let update = ana.editor.type_in(0, true, " UNSEEN");
        rig.send(&ana, update);
        rig.save();
        assert_eq!(rig.db.notes.is_empty(), is_rescue, "{typed:?}");
        assert!(rig.closed.is_empty());
    }
}

#[test]
fn a_claim_without_its_update_settles_nothing() {
    let (mut rig, ana, _) = with_note();
    let clocks = unseen(&rig);
    rig.rescue(&ana, clocks);
    rig.input(Input::Leave(ana.peer));
    rig.save();
    assert_eq!(texts(&rig), ["second", "first", " UNSEEN"]);

    // Nor does one whose update is refused.
    let (mut rig, ana, _) = with_note();
    let clocks = unseen(&rig);
    let (peer, level) = (ana.peer, AccessLevel::View);
    let update = ana.editor.type_in(1, true, " UNSEEN");
    rig.rescue(&ana, clocks);
    rig.input(Input::Level { peer, level });
    rig.send(&ana, update);
    rig.save_all();
    assert_eq!(texts(&rig), ["second", "first", " UNSEEN"]);
}

#[test]
fn nobody_can_claim_the_text_of_somebody_else() {
    let (mut rig, _, bob) = with_note();
    let clocks = unseen(&rig);
    rig.rescue(&bob, clocks);
    let update = bob.editor.type_in(1, true, " UNSEEN");
    rig.send(&bob, update);
    rig.save();
    assert_eq!(rig.db.notes.len(), 1);
}

#[test]
fn one_update_can_bring_a_text_and_put_it_back() {
    let mut rig = Rig::new();
    let (mut ana, mut bob) = apart(&mut rig);
    rig.read(&mut bob);
    let update = bob.editor.move_block(1, 0);
    rig.send(&bob, update);
    rig.save();
    // Typed offline into the old block, and put into the new one when she heard of the move.
    let start = ana.editor.clocks()[&1];
    let typed = ana.editor.type_in(1, true, " LATE");
    rig.read(&mut ana);
    let rescued = ana.editor.type_in(0, true, " LATE");
    let both = y_octo::merge_updates_v1([typed, rescued]).unwrap();
    rig.rescue(&ana, one(start..start + 5));
    rig.send(&ana, both.encode_v1().unwrap());
    rig.save_all();
    rig.wait(20 * SECOND);
    assert!(!rig.has_unsaved() && rig.db.notes.is_empty());
    assert_eq!(texts(&rig), ["second LATE", "first UNSEEN"]);
}

#[test]
fn a_claim_is_not_met_by_text_that_the_server_had() {
    let (mut rig, ana, _) = with_note();
    let clocks = unseen(&rig);
    let old = rig.db.rows[&3].data.to_vec();
    let new = ana.editor.type_in(1, true, " new");
    let both = y_octo::merge_updates_v1([old, new]).unwrap();
    rig.rescue(&ana, clocks);
    rig.send(&ana, both.encode_v1().unwrap());
    rig.save();
    assert_eq!(rig.db.notes.len(), 1);
}

#[test]
fn a_text_that_was_lost_twice_has_to_come_back_twice() {
    let mut rig = Rig::new();
    let (mut ana, bob) = apart(&mut rig);
    let update = ana.editor.type_in(1, true, " UNSEEN");
    rig.send(&ana, update);
    // Both blocks go, one after the other.
    for _ in 0..2 {
        let update = bob.editor.delete_block(0);
        rig.send(&bob, update);
    }
    rig.save_all();
    rig.read(&mut ana);
    let clocks = rig
        .db
        .notes
        .values()
        .flat_map(|note| note.text.clocks.clone());
    let clocks: Vec<_> = clocks.collect();
    assert_eq!(clocks.len(), 2);
    rig.rescue(&ana, clocks);
    let update = ana.editor.add_block(0, "c", " UNSEEN");
    rig.send(&ana, update);
    rig.save();
    assert_eq!(rig.db.notes.len(), 1);
}

#[test]
fn text_that_is_put_back_and_deleted_at_once_does_not_return() {
    let (mut rig, ana, _) = with_note();
    let clocks = unseen(&rig);
    let back = ana.editor.type_in(1, true, " UNSEEN");
    let gone = ana.editor.erase_in(1, 5, 7);
    rig.rescue(&ana, clocks);
    send_merged(&mut rig, &ana, vec![back, gone]);
    assert_eq!(in_the_end(&mut rig), ["second", "first"]);
}

#[test]
fn text_that_is_put_back_into_a_block_that_has_just_gone_comes_back_once() {
    let (mut rig, ana, mut bob) = with_note();
    rig.read(&mut bob);
    let update = bob.editor.delete_block(1);
    rig.send(&bob, update);
    let clocks = unseen(&rig);
    rig.rescue(&ana, clocks);
    let update = ana.editor.type_in(1, true, " UNSEEN");
    rig.send(&ana, update);
    rig.save_all();
    assert_eq!(rig.db.notes.len(), 1, "the newer one");
    assert_eq!(in_the_end(&mut rig), ["second", " UNSEEN"]);
}

#[test]
fn a_text_and_its_copy_that_both_come_too_late_come_back_once() {
    let mut rig = Rig::new();
    let (mut ana, mut bob) = apart(&mut rig);
    rig.read(&mut bob);
    let update = bob.editor.move_block(1, 0);
    rig.send(&bob, update);
    rig.save();
    let start = ana.editor.clocks()[&1];
    let typed = ana.editor.type_in(1, true, " LATE");
    rig.read(&mut ana);
    let copied = ana.editor.type_in(0, true, " LATE");
    let update = bob.editor.delete_block(0);
    rig.send(&bob, update);
    rig.rescue(&ana, one(start..start + 5));
    send_merged(&mut rig, &ana, vec![typed, copied]);
    assert_eq!(in_the_end(&mut rig), [" LATE", "first UNSEEN"]);
}

/// She does not know that the block has moved, and types in the middle of what she had typed.
#[test]
fn text_that_its_author_has_typed_in_the_middle_of_is_a_rescue() {
    let mut rig = Rig::new();
    let (mut ana, bob) = apart(&mut rig);
    let update = bob.editor.move_block(0, 1);
    rig.send(&bob, update);
    rig.save();
    let clocks = unseen(&rig);
    let start = ana.editor.clocks()[&1];
    let typed = ana.editor.type_at(0, 8, " big");
    rig.read(&mut ana);
    let back = ana.editor.type_in(1, true, " UN bigSEEN");
    // She names what stands in front of the new word, the word, and what stands behind it.
    let unseen = clocks[0].clone();
    let cut = unseen.start + 3;
    let named = vec![unseen.start..cut, start..start + 4, cut..unseen.end];
    rig.rescue(&ana, named);
    send_merged(&mut rig, &ana, vec![typed, back]);
    assert_eq!(in_the_end(&mut rig), ["second", "first UN bigSEEN"]);
}

#[test]
fn other_text_with_the_same_letters_does_not_hide_a_rescue() {
    let (mut rig, ana, mut bob) = with_note();
    rig.read(&mut bob);
    let update = bob.editor.delete_block(0);
    rig.send(&bob, update);
    let clocks = unseen(&rig);
    let back = ana.editor.type_in(1, true, " UNSEEN");
    // Into the block that has gone, without knowing.
    let late = ana.editor.type_in(0, true, " UN");
    rig.rescue(&ana, clocks);
    send_merged(&mut rig, &ana, vec![back, late]);
    assert_eq!(in_the_end(&mut rig), [" UN", "first UNSEEN"]);
}

#[test]
fn what_of_a_claim_did_not_arrive_stays_open() {
    let (mut rig, ana, _) = with_note();
    let at = unseen(&rig)[0].start;
    rig.rescue(&ana, vec![at..at + 3, at + 3..at + 7]);
    let update = ana.editor.type_in(1, true, " UN");
    rig.send(&ana, update);
    rig.save();
    let left: Vec<_> = rig
        .db
        .notes
        .iter()
        .map(|(key, note)| (key.clock, &*note.text.text))
        .collect();
    assert_eq!(left, [(at, "SEEN")]);
    assert_eq!(in_the_end(&mut rig), ["second", "first UN", "SEEN"]);
}

#[test]
fn an_answer_that_is_left_out_has_answered_nothing() {
    let (mut rig, ana, _) = with_note();
    let clocks = unseen(&rig);
    rig.rescue(&ana, clocks);
    let update = ana.editor.type_in(1, true, " UNSEEN");
    rig.send(&ana, update);
    let batch = rig.freeze();
    rig.answers = false;
    rig.input(Input::Saved(batch.ended(SaveResult::Conflict)));
    // What she typed into is not on the page that is loaded now.
    let mut body = rig.db.open_body();
    body.content.log.pop();
    for id in [77, 78] {
        let body = body.clone();
        let client = client(id);
        rig.input(Input::Reloaded { body, client });
    }
    assert!(!rig.has_unsaved(), "her update does not fit");
    rig.wait(10 * SECOND);
    assert_eq!(rig.freeze().rows().count(), 1, "the room puts it back");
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

/// Ana types at the end of a block that is gone, and then at its start. She hears of it, her page puts
/// both back, and all of that comes as one update. What she typed is two texts, and never one that runs
/// backwards.
#[test]
fn what_was_typed_at_both_ends_of_a_dead_block_is_put_back_once() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "seen");
    rig.send(&ana, update);
    let update = ana.editor.add_block(1, "b", "second");
    rig.send(&ana, update);
    rig.save_all();
    let mut bob = rig.join(2, 2);
    rig.read(&mut bob);
    let update = bob.editor.delete_block(0);
    rig.send(&bob, update);
    rig.save_all();
    let end = ana.editor.clocks()[&1];
    let mut updates = vec![
        ana.editor.type_in(0, true, " world"),
        ana.editor.type_in(0, false, "hello "),
    ];
    updates.push(ana.editor.add_block(2, "again", "hello  world"));
    rig.rescue(&ana, vec![end + 6..end + 12, end..end + 6]);
    send_merged(&mut rig, &ana, updates);
    rig.save_all();
    assert!(rig.db.notes.is_empty(), "{:?}", rig.db.notes);
    assert_eq!(in_the_end(&mut rig), ["second", "hello  world"]);
}

/// Ana types one letter into her sentence before she hears that it is gone. Her page puts back what she
/// sees, names what stands in front of the letter, the letter and what stands behind it, and nothing comes
/// a second time.
#[test]
fn a_letter_typed_into_a_lost_sentence_is_put_back_with_it() {
    // " UNSEEN" has an "E" twice, and she types a third.
    for (offset, copy) in [(3, " UNESEEN"), (5, " UNSEEEN"), (7, " UNSEENE")] {
        let mut rig = Rig::new();
        let (ana, bob) = apart(&mut rig);
        let update = bob.editor.move_block(0, 1);
        rig.send(&bob, update);
        rig.save_all();
        let sentence = unseen(&rig)[0].clone();
        let letter = ana.editor.clocks()[&1];
        let typed = ana.editor.type_at(0, 5 + offset, "E");
        let again = ana.editor.add_block(1, "again", copy);
        let cut = sentence.start + offset;
        let named = [sentence.start..cut, letter..letter + 1, cut..sentence.end];
        let named = named.into_iter().filter(|range| !range.is_empty());
        rig.rescue(&ana, named.collect());
        send_merged(&mut rig, &ana, vec![typed, again]);
        rig.save_all();
        assert!(rig.db.notes.is_empty(), "{copy}: {:?}", rig.db.notes);
        let mut all = in_the_end(&mut rig);
        all.sort_unstable();
        assert_eq!(all, [copy, "first", "second"]);
    }
}

/// A page says that its next update puts a text back. All that the update adds is read for that, whatever
/// else is on the page, so the server takes the room off its thread for it: for that update of that
/// page, and for none after it.
#[test]
fn an_update_that_is_said_to_put_a_text_back_takes_long() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let bob = rig.join(2, 2);
    let update = ana.editor.add_block(0, "a", "first");
    rig.send(&ana, update);
    let frame = |tab: &Tab, update: &[u8]| Input::Frame {
        peer: tab.peer,
        frame: ClientFrame::Update(OriginalUpdate::new(update.to_vec().into())).encode(),
    };
    let typed = ana.editor.type_in(0, true, "x");
    assert!(!rig.room.is_costly(&frame(&ana, &typed)));
    rig.rescue(&ana, vec![0..5, 7..9]);
    assert!(rig.room.is_costly(&frame(&ana, &typed)));
    assert!(!rig.room.is_costly(&frame(&bob, &typed)), "another page");
    rig.send(&ana, typed);
    let next = ana.editor.type_in(0, true, "y");
    assert!(!rig.room.is_costly(&frame(&ana, &next)), "the one after");
}
