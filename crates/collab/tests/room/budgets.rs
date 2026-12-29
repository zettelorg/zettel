//! Few bytes that make the room keep or do much, and who pays for it.

use bytes::Bytes;
use zettel_api::{AccessLevel, EditRefusal, PageServerMessage};
use zettel_collab::frames::ClientFrame;
use zettel_collab::{Allowance, CloseReason, Input, OriginalUpdate, Output, Policy, SettleNews};

use crate::support::account;
use crate::support::db::Db;
use crate::support::rig::{Rig, Tab, messages};
use crate::unseen::{SECOND, in_the_end, texts};

pub(crate) const MIB: usize = 1 << 20;
pub(crate) const MALLORY: u128 = 66;

/// The bytes that delete one letter by its name, whether it is there or not.
pub(crate) fn delete_letter(client: u64, clock: u64) -> Vec<u8> {
    let mut update = vec![0, 1];
    for number in [client, 1, clock, 1] {
        zettel_doc::engine::lib0::write_uint(&mut update, number);
    }
    update
}

/// The bytes that the room says somebody has made the server read.
fn read_for(rig: &Rig, who: u128) -> usize {
    let read = |said: &Output| {
        let Output::Repeated { account, bytes } = said else {
            return 0;
        };
        if *account == self::account(who) {
            *bytes
        } else {
            0
        }
    };
    rig.said.iter().map(read).sum()
}

/// Ana has written this into a block, and Mallory, who has not seen it, deletes the block.
fn long_text_lost(policy: Policy, text: &str) -> (Rig, Tab, Tab, u64) {
    let mut rig = Rig::with(Db::new(), policy);
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "");
    rig.send(&ana, update);
    rig.save_all();
    let mut mallory = rig.join(2, MALLORY);
    rig.read(&mut mallory);
    let update = ana.editor.type_in(0, true, text);
    rig.send(&ana, update);
    rig.save_all();
    let update = mallory.editor.delete_block(0);
    rig.send(&mallory, update);
    rig.save_all();
    let first = rig.db.notes.values().next().unwrap().text.clock();
    (rig, ana, mallory, first)
}

/// Twelve bytes that take one letter out of a long note made a copy of all of it, for each of them.
#[test]
fn a_letter_of_a_long_note_costs_a_letter() {
    let (mut rig, _, mallory, first) = long_text_lost(Policy::default(), &"a".repeat(2 * MIB));
    let before = rig.room.held();
    assert!(before > 2 * MIB);
    for letter in 0..400 {
        rig.send(&mallory, delete_letter(1, first + 2 * letter));
    }
    assert_eq!(rig.why_closed(&mallory), None);
    let more = rig.room.held() - before;
    assert!(more < MIB, "400 letters take {more} bytes");
    assert!(rig.room.slot().unsaved().bytes < MIB);
    rig.save_all();
    // Nothing is left behind.
    assert!(rig.room.held() < before + MIB / 4);
    let text = in_the_end(&mut rig).concat();
    assert_eq!(text.len(), 2 * MIB - 400);
}

/// Mallory has as many lost texts open as anybody may.
fn with_many_notes(policy: Policy) -> (Rig, Tab, Tab) {
    let count = policy.most_lost_texts;
    let mut rig = Rig::with(Db::new(), policy);
    let ana = rig.join(1, 1);
    let update = ana.editor.add_blocks(count, "x");
    rig.send(&ana, update);
    let update = ana.editor.add_block(0, "a", "Ana's");
    rig.send(&ana, update);
    let update = ana.editor.add_block(0, "b", "a second");
    rig.send(&ana, update);
    rig.save_all();
    let mut mallory = rig.join(2, MALLORY);
    rig.read(&mut mallory);
    for _ in 0..count {
        let update = mallory.editor.kill_without_naming(2);
        mallory.editor.delete_block(2);
        rig.send(&mallory, update);
    }
    rig.save_all();
    assert_eq!(rig.db.notes.len(), count);
    (rig, ana, mallory)
}

fn strikes(rig: &Rig) -> Vec<u128> {
    let strikes = rig.said.iter().filter_map(|said| {
        let Output::Strike(who) = said else {
            return None;
        };
        Some(who.0.as_u128())
    });
    strikes.collect()
}

#[test]
fn nobody_pays_for_the_lost_texts_of_others() {
    let policy = Policy {
        most_lost_texts: 50,
        ..Policy::default()
    };
    let (mut rig, ana, mallory) = with_many_notes(policy);
    let mut bob = rig.join(3, 2);
    rig.read(&mut bob);
    // Bob moves a block in which Ana has just typed,
    let update = ana.editor.type_in(1, true, " words");
    rig.send(&ana, update);
    rig.save_all();
    let update = bob.editor.move_block(1, 0);
    rig.send(&bob, update);
    // and she types in one that he has just deleted.
    let update = bob.editor.delete_block(1);
    rig.send(&bob, update);
    let update = ana.editor.type_in(0, true, "!");
    rig.send(&ana, update);
    assert_eq!(
        (rig.why_closed(&ana), rig.why_closed(&bob)),
        (None, None),
        "{:?}",
        rig.said
    );
    assert_eq!(strikes(&rig), []);
    // Only Mallory may lose nothing more.
    let update = mallory.editor.kill_without_naming(0);
    rig.send(&mallory, update);
    assert!(rig.closed.is_empty(), "nothing in it was unseen");
    rig.save_all();
    assert_eq!(rig.db.notes.len(), 52);
}

#[test]
fn whoever_only_typed_gets_no_strike() {
    let policy = Policy {
        most_lost_texts: 3,
        ..Policy::default()
    };
    let mut rig = Rig::with(Db::new(), policy);
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "Ana's");
    rig.send(&ana, update);
    rig.save_all();
    let mut bob = rig.join(2, 2);
    rig.read(&mut bob);
    let update = bob.editor.delete_block(0);
    rig.send(&bob, update);
    for letter in ["x", "y", "z", "!"] {
        let update = ana.editor.type_in(0, false, letter);
        rig.send(&ana, update);
    }
    assert_eq!(rig.why_closed(&ana), Some(CloseReason::TooLarge));
    assert_eq!(strikes(&rig), []);
    // It is her text, so nobody has made the server put anything back.
    rig.input(Input::Leave(bob.peer));
    rig.save_all();
    assert_eq!(in_the_end(&mut rig), ["x", "y", "z"]);
    let paid = |said: &Output| matches!(said, Output::PutBack { .. });
    assert!(!rig.said.iter().any(paid));
}

/// Mallory deletes, without having seen it, what somebody has typed who is not there. The page has to
/// be read each time.
#[test]
fn whoever_keeps_the_server_busy_has_to_wait() {
    let policy = Policy {
        work_bytes: 10 * MIB,
        ..Policy::default()
    };
    let mut rig = Rig::with(Db::new(), policy);
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "large", &"x".repeat(MIB));
    rig.send(&ana, update);
    let update = ana.editor.add_blocks(40, "x");
    rig.send(&ana, update);
    rig.save_all();
    rig.input(Input::Leave(ana.peer));
    let mut bob = rig.join(2, 2);
    rig.read(&mut bob);
    let mut mallory = rig.join(3, MALLORY);
    rig.read(&mut mallory);
    let kill = |rig: &mut Rig, times: usize| {
        for _ in 0..times {
            let update = mallory.editor.kill_without_naming(0);
            mallory.editor.delete_block(0);
            rig.send(&mallory, update);
        }
        rig.why_closed(&mallory)
    };
    assert_eq!(kill(&mut rig, 5), None);
    assert_eq!(kill(&mut rig, 15), Some(CloseReason::Busy));
    let read = read_for(&rig, MALLORY);
    assert!((10 * MIB..14 * MIB).contains(&read), "{read}");
    // Not on another socket either, but later.
    rig.save_all();
    let again = rig.join(4, MALLORY);
    let update = again.editor.add_block(0, "m", "m");
    rig.send(&again, update);
    assert_eq!(rig.why_closed(&again), Some(CloseReason::Busy));
    let update = bob.editor.add_block(0, "b", "by Bob");
    rig.send(&bob, update);
    assert_eq!(rig.why_closed(&bob), None);
    rig.save_all();
    rig.wait(30 * SECOND);
    let later = rig.join(5, MALLORY);
    let update = later.editor.add_block(0, "m", "m");
    rig.send(&later, update);
    assert_eq!(rig.why_closed(&later), None);
}

/// The page is as large as the server's own letters are far apart from the rest, and none of it is read.
#[test]
fn a_correction_reads_nothing() {
    let (mut rig, ana, mallory, first) = long_text_lost(Policy::default(), &"b".repeat(MIB / 4));
    let update = mallory.editor.add_block(0, "large", &"x".repeat(2 * MIB));
    rig.send(&mallory, update);
    rig.input(Input::Leave(ana.peer));
    rig.save_all();
    rig.said.clear();
    for letter in 0..100 {
        rig.send(&mallory, delete_letter(1, first + 2 * letter));
    }
    rig.save_all();
    assert_eq!(rig.why_closed(&mallory), None);
    let read = |said: &Output| matches!(said, Output::Repeated { .. });
    assert!(!rig.said.iter().any(read));
    let mut texts = texts(&rig);
    texts.sort_by_key(String::len);
    assert_eq!(texts[0].len(), MIB / 4 - 100);
}

/// Whoever joins gets the page as it is, and that has to be kept until all of it is stored.
#[test]
fn pages_for_those_who_wait_count() {
    let policy = Policy {
        share_bytes: 5 * MIB / 2,
        ..Policy::default()
    };
    let mut rig = Rig::with(Db::new(), policy);
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", &"a".repeat(MIB));
    rig.send(&ana, update);
    rig.save_all();
    let update = ana.editor.type_in(0, true, "not saved yet");
    rig.send(&ana, update);
    let before = rig.room.held();
    let tabs: Vec<_> = (10..20).map(|number| rig.join(number, MALLORY)).collect();
    let closed = tabs
        .iter()
        .filter(|tab| rig.why_closed(tab) == Some(CloseReason::Busy));
    assert_eq!(closed.count(), 8);
    let more = rig.room.held() - before;
    assert!((2 * MIB..3 * MIB).contains(&more), "{more}");
    let mut bob = rig.join(30, 2);
    rig.save_all();
    rig.read(&mut bob);
    assert!(bob.editor.text().ends_with("not saved yet"));
}

/// While the page is loaded again, everything waits.
#[test]
fn what_waits_for_the_document_counts_against_its_sender() {
    let policy = Policy {
        share_bytes: MIB,
        share_bytes_read: MIB / 2,
        ..Policy::default()
    };
    let mut rig = Rig::with(Db::new(), policy);
    let (mallory, ana) = (rig.join(1, MALLORY), rig.join(2, 1));
    let update = ana.editor.add_block(0, "first", "first");
    rig.send(&ana, update);
    rig.save_all();
    rig.wait(2 * SECOND);
    rig.answers = false;
    rig.settled(SettleNews::Diverged);
    assert!(rig.room.is_waiting());
    // Each is a small part of a large buffer, as servers read them.
    let update = mallory.editor.add_block(0, "m", &"m".repeat(100_000));
    let frame = ClientFrame::Update(OriginalUpdate::new(update.into())).encode();
    let buffer = Bytes::from([&frame[..], &vec![0; 2 * MIB]].concat());
    let slow = |rig: &Rig| {
        let stop =
            |said: &Output| matches!(said, Output::StopReading(who) if *who == account(MALLORY));
        rig.said.iter().any(stop)
    };
    for sent in 1..=10 {
        rig.frame(&mallory, buffer.slice(..frame.len()));
        assert_eq!(slow(&rig), sent >= 6, "{sent}");
    }
    assert_eq!(rig.why_closed(&mallory), None);
    assert!(rig.room.held() < 11 * MIB / 10);
    rig.frame(&mallory, buffer.slice(..frame.len()));
    assert_eq!(rig.why_closed(&mallory), Some(CloseReason::Busy));
    let update = ana.editor.add_block(0, "a", "by Ana");
    rig.send(&ana, update);
    rig.answers = true;
    rig.answer_reload();
    rig.save_all();
    assert_eq!(texts(&rig), ["by Ana", "first"]);
}

/// A number can be written longer than it has to be, and then a list that is not empty ends with a
/// zero.
#[test]
fn a_deletion_cannot_look_like_none() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let update = ana.editor.add_blocks(3_000, "a");
    rig.send(&ana, update);
    rig.save_all();
    let is_costly = |update: Vec<u8>| {
        let frame = ClientFrame::Update(OriginalUpdate::new(update.into())).encode();
        let peer = ana.peer;
        rig.room.is_costly(&Input::Frame { peer, frame })
    };
    assert!(is_costly(vec![0, 1, 1, 1, 0, 1]));
    assert!(is_costly(vec![0, 1, 1, 1, 0, 0x81, 0x00]));
    assert!(!is_costly(ana.editor.type_in(5, true, "typed")));
}

#[test]
fn a_level_that_comes_back_opens_every_socket() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let (peer, level) = (ana.peer, AccessLevel::View);
    rig.input(Input::Level { peer, level });
    rig.take(ana.peer);
    let update = ana.editor.add_block(0, "a", "a");
    rig.send(&ana, update);
    let (first, reason) = (1, EditRefusal::NotAllowed);
    let refused = PageServerMessage::Refused { first, reason };
    assert_eq!(messages(&rig.take(ana.peer)), [refused]);
    // What is about her budget does not make a reader an editor.
    let (account, allowance) = (account(1), Allowance::Everything);
    rig.input(Input::Allow { account, allowance });
    assert_eq!(rig.why_closed(&ana), None);
    let level = AccessLevel::Edit;
    rig.input(Input::Level { peer, level });
    assert_eq!(rig.why_closed(&ana), Some(CloseReason::Restarting));
}

#[test]
fn long_texts_are_limited_by_their_size() {
    let policy = Policy {
        share_bytes: MIB,
        ..Policy::default()
    };
    let mut rig = Rig::with(Db::new(), policy);
    let ana = rig.join(1, 1);
    for block in 0..3 {
        let text = "x".repeat(MIB / 3);
        let update = ana.editor.add_block(0, &format!("b{block}"), &text);
        rig.send(&ana, update);
        rig.save_all();
    }
    let mut mallory = rig.join(2, MALLORY);
    rig.read(&mut mallory);
    let kill = |rig: &mut Rig| {
        let update = mallory.editor.kill_without_naming(0);
        mallory.editor.delete_block(0);
        rig.send(&mallory, update);
        rig.save_all();
        rig.why_closed(&mallory)
    };
    // Each is kept, and written out once more.
    assert_eq!(kill(&mut rig), None);
    assert_eq!(kill(&mut rig), Some(CloseReason::TooLarge));
    assert_eq!(rig.db.notes.len(), 1);
}

/// A note was open when the server stopped. Its author, who has not heard of it, deletes a part.
#[test]
fn a_note_from_before_the_restart_loses_only_what_its_author_deletes() {
    let (rig, _, _, first) = long_text_lost(Policy::default(), "one two");
    let mut rig = Rig::with(rig.db, Policy::default());
    let ana = rig.join(5, 1);
    rig.send(&ana, delete_letter(1, first));
    rig.save_all();
    assert_eq!(in_the_end(&mut rig), ["ne two"]);
}

/// A deletion that is refused makes the server load the page again.
#[test]
fn refused_deletions_are_work_as_well() {
    let policy = Policy {
        most_lost_texts: 1,
        work_bytes: 7 * MIB / 2,
        ..Policy::default()
    };
    let mut rig = Rig::with(Db::new(), policy);
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "large", &"x".repeat(MIB));
    rig.send(&ana, update);
    let update = ana.editor.add_table(2);
    rig.send(&ana, update);
    rig.save_all();
    let kill = |rig: &mut Rig, socket| {
        let mut mallory = rig.join(socket, MALLORY);
        rig.read(&mut mallory);
        rig.send(&mallory, mallory.editor.kill_without_naming(0));
        rig.why_closed(&mallory).unwrap()
    };
    let why: Vec<_> = (10..16).map(|socket| kill(&mut rig, socket)).collect();
    let (refused, busy) = (CloseReason::TooLarge, CloseReason::Busy);
    assert_eq!(why, [refused, refused, refused, refused, busy, busy]);
    assert_eq!(rig.why_closed(&ana), None);
}

/// Mallory says that she puts back a text, and sends what looks like it for as long as possible.
#[test]
fn looking_for_what_is_not_there_is_work() {
    let policy = Policy {
        work_bytes: 20 * MIB,
        ..Policy::default()
    };
    let mut rig = Rig::with(Db::new(), policy);
    let mallory = rig.join(1, MALLORY);
    let update = mallory.editor.add_block(0, "m", &("a".repeat(2_000) + "b"));
    rig.send(&mallory, update);
    rig.save_all();
    let update = mallory.editor.kill_without_naming(0);
    rig.send(&mallory, update);
    rig.save_all();
    let clocks = rig.db.notes.values().next().unwrap().text.clocks.clone();
    for number in 0..3 {
        assert_eq!(rig.why_closed(&mallory), None);
        rig.rescue(&mallory, clocks.clone());
        let id = format!("n{number}");
        let update = mallory.editor.add_block(0, &id, &"a".repeat(20_000));
        rig.send(&mallory, update);
    }
    assert_eq!(rig.why_closed(&mallory), Some(CloseReason::Busy));
}

/// So many strings of one letter under the next clock of a client, each between the same two letters
/// of a text, byte by byte.
fn strings_between(client: u64, clock: u64, sides: [(u64, u64); 2], strings: u64) -> Vec<u8> {
    let [left, right] = sides;
    let write = |update: &mut Vec<u8>, numbers: &[u64]| {
        for number in numbers {
            zettel_doc::engine::lib0::write_uint(update, *number);
        }
    };
    let mut update = vec![1];
    write(&mut update, &[strings, client, clock]);
    for _ in 0..strings {
        // A string with something on its left and something on its right, and its one letter.
        update.push(0xc4);
        write(&mut update, &[left.0, left.1, right.0, right.1, 1]);
        update.push(b'b');
    }
    update.push(0);
    update
}

/// Mallory says that she puts a text back, and writes a letter at many places of a long page. To see
/// what stands between two of them the page is read, 32 times for 33 letters. She pays for each time
/// before it, and the page is not read once she has to wait.
#[test]
fn looking_at_the_page_for_what_is_put_back_is_work() {
    let policy = Policy {
        work_bytes: 20 * MIB,
        ..Policy::default()
    };
    let mut rig = Rig::with(Db::new(), policy);
    let mallory = rig.join(1, MALLORY);
    rig.send(&mallory, mallory.editor.add_block(0, "m", "a"));
    rig.send(&mallory, mallory.editor.type_in(0, true, "c"));
    let update = mallory.editor.add_block(1, "large", &"x".repeat(MIB));
    rig.send(&mallory, update);
    rig.save_all();
    let letters = mallory.editor.named_letters().swap_remove(0);
    let sides = [letters[0], letters[1]].map(|(client, clock, _)| (client, clock));
    let clock = mallory.editor.clocks()[&1];
    assert_eq!(read_for(&rig, MALLORY), 0);
    // What she says that she puts back: a letter that nobody waits for.
    let named: Vec<_> = std::iter::once(0..1).collect();
    rig.rescue(&mallory, named.clone());
    rig.send(&mallory, strings_between(1, clock, sides, 33));
    assert_eq!(rig.why_closed(&mallory), None);
    // Twenty looks at a page of a little more than 1 MiB, and none of the twelve after them.
    let looked = read_for(&rig, MALLORY);
    assert!((20 * MIB..20 * MIB + MIB / 2).contains(&looked), "{looked}");
    rig.rescue(&mallory, named);
    rig.send(&mallory, strings_between(1, clock + 33, sides, 33));
    assert_eq!(rig.why_closed(&mallory), Some(CloseReason::Busy));
    assert_eq!(read_for(&rig, MALLORY), looked);
    // What she wrote is on the page, as letters of hers.
    rig.save_all();
    assert_eq!(texts(&rig)[0], format!("a{}c", "b".repeat(33)));
}

/// Bob has worked offline on a large page. He has deleted twenty blocks in which people had typed who
/// have left since, and sends that one by one.
#[test]
fn an_honest_evening_is_not_too_much_work() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "large", &"x".repeat(7 * MIB));
    rig.send(&ana, update);
    rig.save_all();
    let update = ana.editor.add_block(1, "larger", &"y".repeat(5 * MIB));
    rig.send(&ana, update);
    let update = ana.editor.add_blocks(20, "seen");
    rig.send(&ana, update);
    rig.save_all();
    let mut bob = rig.join(2, 2);
    rig.read(&mut bob);
    for block in 0..20 {
        let update = ana.editor.type_in(block, true, " unseen");
        rig.send(&ana, update);
    }
    rig.save_all();
    rig.input(Input::Leave(ana.peer));
    for _ in 0..20 {
        let update = bob.editor.delete_block(0);
        rig.send(&bob, update);
    }
    assert_eq!(rig.why_closed(&bob), None);
    rig.save_all();
    assert_eq!(texts(&rig).len(), 22);
}

/// Whoever deletes makes room, so that goes on.
#[test]
fn a_full_page_takes_what_deletes_and_refuses_what_adds() {
    let mut rig = Rig::new();
    let (ana, bob) = (rig.join(1, 1), rig.join(2, 2));
    rig.send(&ana, ana.editor.add_block(0, "a", "text"));
    rig.save_all();
    rig.send(&ana, ana.editor.delete_block(0));
    let account = account(1);
    let full = Allowance::Full;
    let added = ana.editor.add_block(0, "b", "more");
    rig.input(Input::Allow {
        account,
        allowance: full,
    });
    rig.send(&ana, added);
    rig.input(Input::Allow {
        account,
        allowance: Allowance::Everything,
    });
    rig.save_all();
    assert_eq!(rig.why_closed(&ana), Some(CloseReason::TooLarge));
    assert_eq!(rig.why_closed(&bob), None);
    assert_eq!(rig.db.last(), 2);
}

/// On a page of any size. A thread of its own for each would cost more than the cursor.
#[test]
fn a_cursor_is_never_costly() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    rig.send(&ana, ana.editor.add_blocks(19_000, "a long page"));
    let frame = |bytes: Vec<u8>| Input::Frame {
        peer: ana.peer,
        frame: bytes.into(),
    };
    assert!(rig.room.is_costly(&frame(vec![0, 2, 2, 0, 0])));
    assert!(!rig.room.is_costly(&frame(vec![1, 1, 0])));
}
