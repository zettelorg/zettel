//! Coming to a page, and coming back.

use std::time::Duration;

use bytes::Bytes;
use zettel_api::{AccessLevel, PageServerMessage};
use zettel_collab::frames::ServerFrame;
use zettel_collab::{
    CloseReason, Entering, Have, History, Input, Output, PeerId, Policy, StateVector,
};

use crate::support::db::Db;
use crate::support::rig::{Rig, SERVER, Tab, logs, messages};

const READY: PageServerMessage = PageServerMessage::Ready {
    level: AccessLevel::Edit,
};

fn enter_through(rig: &mut Rig, tab: &Tab, seq: u32) {
    let have = Have::Through(rig.db.point(seq));
    let (peer, level) = (tab.peer, AccessLevel::Edit);
    rig.input(Input::Enter(Entering { peer, level, have }));
}

fn gaps(rig: &Rig) -> usize {
    rig.said
        .iter()
        .filter(|said| matches!(said, Output::JoinGap(_)))
        .count()
}

/// So many stored blocks by a person who is still there.
fn with_blocks(rig: &mut Rig, blocks: usize) -> Tab {
    let mut ana = rig.join(1, 1);
    for index in 0..blocks {
        let update = ana.editor.add_block(index, &format!("b{index}"), "text");
        rig.send(&ana, update);
        rig.save();
    }
    rig.read(&mut ana);
    ana
}

#[test]
fn a_place_keeps_the_room_open_and_says_nothing() {
    let mut rig = Rig::new();
    let tab = Tab::new(1, 1);
    rig.reserve(&tab);
    rig.wait(Duration::from_mins(5));
    assert!(rig.said.is_empty(), "{:?}", rig.said);
    assert!(rig.take(tab.peer).is_empty());
    // Not even when somebody else types.
    let bob = rig.join(2, 2);
    let update = bob.editor.add_block(0, "a", "secret");
    rig.send(&bob, update);
    rig.save();
    assert!(rig.take(tab.peer).is_empty());

    rig.input(Input::Leave(bob.peer));
    rig.input(Input::Leave(tab.peer));
    rig.wait(Duration::from_mins(5));
    assert!(
        rig.said
            .iter()
            .any(|said| matches!(said, Output::Settle(_)))
    );
}

#[test]
fn a_document_waits_until_all_of_it_is_stored() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "not saved yet");
    rig.send(&ana, update);
    let batch = rig.freeze();
    // This one is in the document too, and not in the batch that is out.
    let update = ana.editor.add_block(1, "b", "nor this");
    rig.send(&ana, update);

    let mut bob = Tab::new(2, 2);
    rig.reserve(&bob);
    rig.enter(&bob, AccessLevel::Edit);
    // And this one comes after it was made, and is stored together with the second.
    let update = ana.editor.add_block(2, "c", "after");
    rig.send(&ana, update);
    assert!(rig.take(bob.peer).is_empty());
    let result = rig.db.save(&batch, rig.db.epoch);
    rig.input(Input::Saved(batch.ended(result)));
    assert!(rig.take(bob.peer).is_empty());

    rig.save();
    let frames = rig.read(&mut bob);
    let [
        ServerFrame::Document(document),
        ServerFrame::Log(log),
        ServerFrame::Message(ready),
    ] = &frames[..]
    else {
        panic!("{frames:?}")
    };
    assert_eq!(document.through, rig.db.point(2));
    assert_eq!((log.through, log.entries.len()), (rig.db.point(3), 1));
    assert_eq!(*ready, READY);
    assert_eq!(bob.editor.text(), "not saved yet\nnor this\nafter");
}

#[test]
fn a_document_that_is_stored_already_comes_at_once() {
    let mut rig = Rig::new();
    with_blocks(&mut rig, 2);
    let bob = Tab::new(2, 2);
    rig.reserve(&bob);
    let level = AccessLevel::View;
    let have = Have::Document {
        state_vector: StateVector::new(Bytes::from_static(&[0])),
        history: History::Restored,
    };
    let peer = bob.peer;
    rig.input(Input::Enter(Entering { peer, level, have }));
    let frames = rig.take(peer);
    let ServerFrame::Document(document) = &frames[0] else {
        panic!("{frames:?}")
    };
    assert_eq!(document.history, History::Restored);
    assert_eq!(messages(&frames), [PageServerMessage::Ready { level }]);
}

/// Fifty people open the same large page. It is made once, and is in memory once, for as long as nothing is written.
#[test]
fn all_who_have_nothing_get_the_same_bytes_until_somebody_writes() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    rig.send(&ana, ana.editor.add_blocks(2_000, "a line of the page"));
    rig.save_all();
    let mut number = 1;
    let mut come = |rig: &mut Rig, state_vector: Vec<u8>| {
        number += 1;
        let tab = Tab::new(number, 2);
        rig.reserve(&tab);
        let have = Have::Document {
            state_vector: StateVector::new(state_vector.into()),
            history: History::NothingToSay,
        };
        let entering = Entering {
            peer: tab.peer,
            level: AccessLevel::Edit,
            have,
        };
        let out = rig.room.handle(Input::Enter(entering), rig.now);
        let frames = out.into_iter().filter_map(|output| {
            let Output::Send { to, frame } = output else {
                return None;
            };
            (to == [tab.peer]).then_some(frame)
        });
        let frames: Vec<_> = frames.collect();
        assert_eq!(frames.len(), 2, "the document, and `ready`");
        frames[0].clone()
    };
    let before = rig.room.held();
    let first = come(&mut rig, vec![0]);
    let (kept, second) = (rig.room.held(), come(&mut rig, vec![0]));
    assert!(kept >= before + first.len(), "it is not counted");
    assert_eq!(first.as_ptr(), second.as_ptr(), "it was made again");
    // Whoever has something gets what they lack.
    let known = ana.editor.state_vector();
    assert!(come(&mut rig, known).len() < 1_000);
    // Nobody gets an old one.
    rig.send(&ana, ana.editor.type_at(0, 0, "new: "));
    rig.save_all();
    let next = come(&mut rig, vec![0]);
    let ServerFrame::Document(document) = ServerFrame::decode(&next).unwrap() else {
        panic!("no document")
    };
    assert_eq!(document.through, rig.db.point(2));
    assert!(next.len() > first.len());
    // And it goes by itself.
    rig.wait(Duration::from_secs(6));
    assert!(rig.room.held() < kept);
    let after = come(&mut rig, vec![0]);
    assert_eq!(after, next);
}

#[test]
fn who_has_read_the_log_goes_on_from_there() {
    let mut rig = Rig::new();
    let mut ana = with_blocks(&mut rig, 3);
    let mut bob = Tab::new(2, 2);
    rig.reserve(&bob);
    enter_through(&mut rig, &bob, 1);
    let frames = rig.take(bob.peer);
    assert_eq!(logs(&frames)[0].entries.len(), 2);
    assert_eq!(logs(&frames)[0].through, rig.db.point(3));
    assert_eq!(messages(&frames), [READY]);

    // Up to date: only `ready`.
    bob = Tab::new(3, 2);
    rig.reserve(&bob);
    enter_through(&mut rig, &bob, 3);
    let frames = rig.take(bob.peer);
    assert!(logs(&frames).is_empty());
    assert_eq!(messages(&frames), [READY]);
    rig.read(&mut ana);
}

#[test]
fn a_catch_up_has_the_entries_of_the_same_client_too() {
    let mut rig = Rig::new();
    let ana = with_blocks(&mut rig, 2);
    let update = ana.editor.add_block(2, "c", "sent before the line broke");
    rig.send(&ana, update);
    // Back on a new socket, before the save, and before the server has noticed anything.
    let mut again = Tab {
        peer: PeerId(9),
        ..Tab::new(1, 1)
    };
    rig.reserve(&again);
    enter_through(&mut rig, &again, 1);
    assert_eq!(rig.why_closed(&ana), Some(CloseReason::ClientIdTaken));
    let frames = rig.take(again.peer);
    assert_eq!(logs(&frames)[0].entries.len(), 1);
    // What the old socket had sent is news for the new one.
    rig.save();
    let frames = rig.take(again.peer);
    assert_eq!(logs(&frames)[0].entries.len(), 1);
    assert_eq!(logs(&frames)[0].received, 0);
    // The browser sends it once more, and is told that it is stored.
    again.editor = ana.editor;
    rig.send(&again, rig.db.rows[&3].data.to_vec());
    assert_eq!(logs(&rig.take(again.peer))[0].received, 1);
    assert_eq!(rig.db.last(), 3);
}

#[test]
fn an_edit_that_is_sent_again_is_confirmed_only_when_it_is_stored() {
    let mut rig = Rig::new();
    let ana = with_blocks(&mut rig, 1);
    let update = ana.editor.add_block(1, "b", "taken, and not saved");
    rig.send(&ana, update.clone());
    let again = Tab {
        peer: PeerId(9),
        ..Tab::new(1, 1)
    };
    rig.reserve(&again);
    enter_through(&mut rig, &again, 1);
    rig.take(again.peer);
    // It brings nothing new, and what it repeats is not stored.
    rig.send(&again, update);
    assert!(rig.take(again.peer).is_empty());
    rig.save();
    assert_eq!(logs(&rig.take(again.peer))[0].received, 1);
}

#[test]
fn a_reader_of_the_table_can_be_ahead_of_the_room() {
    let mut rig = Rig::new();
    let ana = with_blocks(&mut rig, 1);
    let bob = Tab::new(2, 2);
    rig.reserve(&bob);
    let update = ana.editor.add_block(1, "b", "text");
    rig.send(&ana, update);
    let batch = rig.freeze();
    let result = rig.db.save(&batch, rig.db.epoch);
    // The commit is done, and the room has not heard of it.
    enter_through(&mut rig, &bob, 2);
    assert_eq!(messages(&rig.take(bob.peer)), [READY]);
    rig.input(Input::Saved(batch.ended(result)));
    assert!(rig.take(bob.peer).is_empty(), "it has that entry");
    let update = ana.editor.add_block(2, "c", "text");
    rig.send(&ana, update);
    rig.save();
    let frames = rig.take(bob.peer);
    assert_eq!(logs(&frames)[0].entries.len(), 1);
}

#[test]
fn who_is_too_far_behind_reads_on_from_the_table() {
    let policy = Policy {
        tail_rows: 2,
        ..Policy::default()
    };
    let mut rig = Rig::with(Db::new(), policy);
    with_blocks(&mut rig, 5);
    let bob = Tab::new(2, 2);
    rig.reserve(&bob);
    for tries in 1..=5 {
        enter_through(&mut rig, &bob, 2);
        assert_eq!(gaps(&rig), tries);
        assert!(rig.take(bob.peer).is_empty());
    }
    assert_eq!(rig.why_closed(&bob), None);
    enter_through(&mut rig, &bob, 2);
    assert_eq!(rig.why_closed(&bob), Some(CloseReason::Busy));

    let cleo = Tab::new(3, 3);
    rig.reserve(&cleo);
    enter_through(&mut rig, &cleo, 3);
    assert_eq!(logs(&rig.take(cleo.peer))[0].entries.len(), 2);
}

#[test]
fn a_point_of_another_life_never_counts_as_known() {
    let mut rig = Rig::new();
    with_blocks(&mut rig, 3);
    let bob = Tab::new(2, 2);
    rig.reserve(&bob);
    let mut other = rig.db.clone();
    other.take_over(77);
    for row in other.rows.values_mut() {
        row.writer = other.epoch;
    }
    let have = Have::Through(other.point(2));
    let (peer, level) = (bob.peer, AccessLevel::Edit);
    rig.input(Input::Enter(Entering { peer, level, have }));
    assert!(rig.take(bob.peer).is_empty());
    assert_eq!(gaps(&rig), 1);
}

#[test]
fn an_id_belongs_to_one_account() {
    let mut rig = Rig::new();
    let ana = with_blocks(&mut rig, 1);
    let mallory = Tab {
        who: 2,
        peer: PeerId(9),
        ..Tab::new(1, 1)
    };
    rig.reserve(&mallory);
    assert_eq!(rig.why_closed(&mallory), Some(CloseReason::ClientIdTaken));
    assert_eq!(rig.why_closed(&ana), None);

    // Also when she has gone, and when the room has been closed since.
    rig.input(Input::Leave(ana.peer));
    let mallory = Tab {
        peer: PeerId(10),
        ..mallory
    };
    rig.reserve(&mallory);
    assert_eq!(rig.why_closed(&mallory), Some(CloseReason::ClientIdTaken));
    let mut rig = Rig::with(rig.db, Policy::default());
    rig.reserve(&mallory);
    assert_eq!(rig.why_closed(&mallory), Some(CloseReason::ClientIdTaken));
}

#[test]
fn the_ids_of_the_server_belong_to_nobody() {
    let mut rig = Rig::new();
    let ana = with_blocks(&mut rig, 1);
    crate::edits::append(&mut rig, 1, "by the server");
    rig.save();
    let mallory = Tab {
        peer: PeerId(9),
        ..Tab::new(SERVER, 2)
    };
    rig.reserve(&mallory);
    assert_eq!(rig.why_closed(&mallory), Some(CloseReason::ClientIdTaken));
    assert_eq!(rig.why_closed(&ana), None);
}

#[test]
fn an_id_that_nobody_used_is_free_again() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    rig.input(Input::Leave(ana.peer));
    let bob = Tab {
        peer: PeerId(9),
        ..Tab::new(1, 2)
    };
    rig.reserve(&bob);
    assert_eq!(rig.why_closed(&bob), None);
}

#[test]
fn two_tabs_of_one_person_are_two() {
    let mut rig = Rig::new();
    let mut one = rig.join(1, 1);
    let mut two = rig.join(2, 1);
    let update = one.editor.add_block(0, "a", "hello");
    rig.send(&one, update);
    rig.save();
    assert!(logs(&rig.read(&mut one))[0].entries.is_empty());
    assert_eq!(logs(&rig.read(&mut two))[0].entries.len(), 1);
    assert_eq!(two.editor.text(), "hello");
}

#[test]
fn nobody_sends_anything_before_ready() {
    let mut rig = Rig::new();
    let tab = Tab::new(1, 1);
    rig.reserve(&tab);
    let update = tab.editor.add_block(0, "a", "too early");
    rig.send(&tab, update);
    assert_eq!(rig.why_closed(&tab), Some(CloseReason::Invalid));
    assert!(!rig.has_unsaved());
}

#[test]
fn a_second_join_closes_the_socket() {
    let table: serde_json::Value = serde_json::from_str(include_str!("../frames.json")).unwrap();
    for row in table["broken_once_joined"].as_array().unwrap() {
        let mut rig = Rig::new();
        let tab = rig.join(1, 1);
        rig.frame(
            &tab,
            hex::decode(row["hex"].as_str().unwrap()).unwrap().into(),
        );
        let code = rig.why_closed(&tab).unwrap().code();
        assert_eq!(row["close"], code, "{}", row["name"]);
    }
}

#[test]
fn a_state_vector_that_cannot_be_read_closes_the_socket() {
    let mut rig = Rig::new();
    let tab = Tab::new(1, 1);
    rig.reserve(&tab);
    let have = Have::Document {
        state_vector: StateVector::new(Bytes::from_static(&[0xff; 9])),
        history: History::NothingToSay,
    };
    let (peer, level) = (tab.peer, AccessLevel::Edit);
    rig.input(Input::Enter(Entering { peer, level, have }));
    assert_eq!(rig.why_closed(&tab), Some(CloseReason::Invalid));
}

/// The check began before the right was taken away, and ended after it.
#[test]
fn a_right_that_is_taken_away_while_joining_stays_away() {
    let mut rig = Rig::new();
    let tab = Tab::new(1, 1);
    rig.reserve(&tab);
    let (peer, level) = (tab.peer, AccessLevel::View);
    rig.input(Input::Level { peer, level });
    rig.enter(&tab, AccessLevel::Edit);
    assert_eq!(
        messages(&rig.take(peer)),
        [PageServerMessage::Ready { level }]
    );

    // Also when it has to read on from the table first.
    let policy = Policy {
        tail_rows: 1,
        ..Policy::default()
    };
    let mut rig = Rig::with(Db::new(), policy);
    with_blocks(&mut rig, 4);
    let bob = Tab::new(2, 2);
    rig.reserve(&bob);
    let peer = bob.peer;
    rig.input(Input::Level { peer, level });
    enter_through(&mut rig, &bob, 1);
    enter_through(&mut rig, &bob, 4);
    assert_eq!(
        messages(&rig.take(peer)),
        [PageServerMessage::Ready { level }]
    );
}

#[test]
fn a_right_that_changes_while_a_document_waits_is_the_one_that_counts() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "text");
    rig.send(&ana, update);
    let bob = Tab::new(2, 2);
    rig.reserve(&bob);
    rig.enter(&bob, AccessLevel::Edit);
    let (peer, level) = (bob.peer, AccessLevel::View);
    rig.input(Input::Level { peer, level });
    rig.save();
    assert_eq!(
        messages(&rig.take(peer)),
        [PageServerMessage::Ready { level }]
    );
}
