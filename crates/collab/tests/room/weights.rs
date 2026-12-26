//! What the room says that it holds, compared with what the allocator gets back when it goes.

use bytes::Bytes;
use zettel_collab::frames::ClientFrame;
use zettel_collab::{
    EditRefused, EditTicket, Input, OriginalUpdate, Output, Plan, Policy, SettleNews,
};
use zettel_doc::engine::{Edit, Element, NodePath, TextRun};

use crate::budgets::{MALLORY, MIB, delete_letter};
use crate::support::account;
use crate::support::db::Db;
use crate::support::fragile::{BOOM, Fragile};
use crate::support::rig::{Rig, Tab};
use crate::unseen::SECOND;

/// What the allocator gets back when the room goes, and what the room has said.
fn weigh(rig: Rig<Fragile>) -> (usize, usize) {
    let Rig { room, .. } = rig;
    let said = room.held();
    let gone = allocation_counter::measure(|| drop(room)).bytes_current;
    (usize::try_from(-gone).unwrap(), said)
}

/// Servers read many frames into one large buffer. An update of a few bytes is a part of it, and would
/// keep all of it.
#[test]
fn a_small_frame_does_not_keep_its_large_buffer() {
    for is_waiting in [false, true] {
        let mut rig: Rig<Fragile> = Rig::open(Db::new(), Policy::default());
        let ana = rig.join(1, 1);
        let update = ana.editor.add_block(0, "a", "a");
        rig.send(&ana, update);
        rig.save_all();
        if is_waiting {
            rig.wait(2 * SECOND);
            rig.answers = false;
            rig.settled(SettleNews::Diverged);
        }
        for _ in 0..10 {
            let update = ana.editor.type_in(0, true, "x");
            let frame = ClientFrame::Update(OriginalUpdate::new(update.into())).encode();
            let buffer = Bytes::from([&frame[..], &vec![0; MIB]].concat());
            rig.frame(&ana, buffer.slice(..frame.len()));
        }
        assert_eq!(rig.room.is_waiting(), is_waiting);
        let (really, _) = weigh(rig);
        assert!(really < 100_000, "{really}");
    }
}

#[test]
fn what_the_server_puts_back_takes_no_more_than_it_says() {
    let mut rig: Rig<Fragile> = Rig::open(Db::new(), Policy::default());
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", &"x".repeat(133_000));
    rig.send(&ana, update);
    rig.save_all();
    let bob = rig.join(2, 2);
    rig.input(Input::Leave(ana.peer));
    let update = bob.editor.kill_without_naming(0);
    rig.send(&bob, update);
    rig.save_all();
    let (really, said) = weigh(rig);
    assert!(really <= said, "{really} and not {said}");
}

/// The engine leaves room at the end of a page that it writes, as much again if the page is of an
/// unlucky length.
#[test]
fn pages_for_those_who_wait_take_no_more_than_the_room_says() {
    let mut rig: Rig<Fragile> = Rig::open(Db::new(), Policy::default());
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", &"x".repeat(MIB));
    rig.send(&ana, update);
    rig.save_all();
    let update = ana.editor.type_in(0, true, "not saved yet");
    rig.send(&ana, update);
    for number in 2..6 {
        rig.join(number, 2);
    }
    let (really, said) = weigh(rig);
    assert!(really > 4 * MIB);
    assert!(really <= said, "{really} and not {said}");
}

/// What is gone from a note is noted twice: as it is now, and as the database has it.
#[test]
fn what_is_gone_from_a_note_takes_no_more_than_the_room_says() {
    let policy = Policy {
        tail_rows: 1,
        ..Policy::default()
    };
    let mut rig: Rig<Fragile> = Rig::open(Db::new(), policy);
    let ana = rig.join(1, 1);
    let bob = rig.join(2, 2);
    let update = ana.editor.add_block(0, "a", &"a".repeat(6_000));
    rig.send(&ana, update);
    let update = ana.editor.kill_without_naming(0);
    rig.send(&bob, update);
    rig.save_all();
    let first = rig.db.notes.values().next().unwrap().text.clock();
    for letter in 0..2_900 {
        rig.send(&bob, delete_letter(1, first + 2 * letter));
    }
    rig.save_all();
    assert_eq!(rig.db.notes.len(), 1);
    let (really, said) = weigh(rig);
    assert!(really > 90_000 && really <= said, "{really} and not {said}");
}

/// A batch counted as lost, and went again. Both tries end while the page is being loaded. After the
/// first outcome the page is loaded once more, and the second is all that still has the batch.
#[test]
fn an_outcome_that_waits_counts_with_its_batch() {
    let policy = Policy {
        tail_rows: 1,
        ..Policy::default()
    };
    let mut rig: Rig<Fragile> = Rig::open(Db::new(), policy);
    let ana = rig.join(1, 1);
    let mallory = rig.join(2, MALLORY);
    let other = rig.join(3, MALLORY);
    let update = ana.editor.add_block(0, "a", &"a".repeat(MIB / 2));
    rig.send(&ana, update);
    let update = ana.editor.add_block(0, "b", "b");
    rig.send(&ana, update);
    let batch = rig.freeze();
    rig.wait(60 * SECOND);
    let again = rig.freeze();
    rig.answers = false;
    let result = rig.db.save(&batch, rig.db.epoch);
    let boom = |tab: &Tab| tab.editor.add_block(0, "x", BOOM);
    rig.send(&mallory, boom(&mallory));
    rig.input(Input::Saved(batch.ended(result)));
    rig.send(&other, boom(&other));
    rig.input(Input::Saved(again.ended(result)));
    drop((batch, again));
    rig.answer_reload();
    assert!(rig.room.is_waiting() && !rig.has_unsaved());
    let (really, said) = weigh(rig);
    assert!(
        really > MIB / 2 && really <= said,
        "{really} and not {said}"
    );
}

/// The API goes on asking for changes while the page is being loaded.
#[test]
fn changes_that_wait_count_against_their_author() {
    let mut rig: Rig<Fragile> = Rig::open(Db::new(), Policy::default());
    let mallory = rig.join(1, MALLORY);
    rig.answers = false;
    let boom = mallory.editor.add_block(0, "x", BOOM);
    rig.send(&mallory, boom);
    assert!(rig.room.is_waiting());
    for ticket in 0..50 {
        rig.input(change(7, ticket, "x".repeat(MIB)));
    }
    rig.input(change(8, 50, "x".repeat(MIB)));
    let busy = |said: &&Output| {
        let busy = Err(EditRefused::Busy);
        matches!(said, Output::Answer { result, .. } if *result == busy)
    };
    assert_eq!(rig.said.iter().filter(busy).count(), 43);
    let (really, said) = weigh(rig);
    assert!(really > 8 * MIB && really < 9 * MIB, "{really}");
    assert!(really <= said, "{really} and not {said}");
}

/// A page that is not saved yet, and somebody who asks a hundred thousand times for what is there.
fn with_changes_of_nothing() -> Rig<Fragile> {
    let mut rig: Rig<Fragile> = Rig::open(Db::new(), Policy::default());
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "not saved yet");
    rig.send(&ana, update);
    for ticket in 0..100_000 {
        let (plan, ticket) = (Plan::new(0, |_, _| Ok(Vec::new())), EditTicket(ticket));
        let author = account(7);
        rig.input(Input::Edit {
            plan,
            author,
            ticket,
        });
    }
    rig
}

/// Changes that change nothing wait as well, until the page as it was is stored.
#[test]
fn changes_of_nothing_count_too() {
    let answers = |rig: &Rig<Fragile>| {
        let is_answer = |said: &&Output| matches!(said, Output::Answer { .. });
        rig.said.iter().filter(is_answer).count()
    };
    let rig = with_changes_of_nothing();
    let refused = answers(&rig);
    assert!(refused > 70_000 && refused < 100_000, "{refused}");
    let (really, said) = weigh(rig);
    assert!(
        really > 500_000 && really <= said,
        "{really} and not {said}"
    );
    // Everybody is answered, and nothing stays behind.
    let mut rig = with_changes_of_nothing();
    rig.save_all();
    assert_eq!(answers(&rig), 100_000);
    let (_, said) = weigh(rig);
    assert!(said < 500_000, "{said}");
}

fn change(author: u128, ticket: u64, text: String) -> Input {
    let bytes = text.capacity();
    let plan = Plan::new(bytes, move |_, _| {
        let block = Element::new("textBlock").with_child(TextRun::new(&text));
        let (parent, index, nodes) = (NodePath::ROOT, 0, vec![block.into()]);
        Ok(vec![Edit::Insert {
            parent,
            index,
            nodes,
        }])
    });
    let (author, ticket) = (account(author), EditTicket(ticket));
    Input::Edit {
        plan,
        author,
        ticket,
    }
}
