//! What happens by itself.

use std::time::Duration;

use zettel_api::{PageServerMessage, StorageState};
use zettel_collab::{
    Input, LogSeq, Output, Policy, SaveResult, SettleNews, SettleWish, SnapshotNews,
};

use crate::edits::append;
use crate::support::db::Db;
use crate::support::rig::{Rig, Tab, logs, messages};

const SECOND: Duration = Duration::from_secs(1);

fn storage(state: StorageState) -> PageServerMessage {
    PageServerMessage::Storage { state }
}

fn wishes(rig: &mut Rig) -> Vec<SettleWish> {
    let mut wishes = Vec::new();
    for said in std::mem::take(&mut rig.said) {
        if let Output::Settle(wish) = said {
            wishes.push(wish);
        }
    }
    wishes
}

fn settled(rig: &mut Rig, snapshot: SnapshotNews) {
    rig.settled(SettleNews::Done(snapshot));
}

fn type_and_save(rig: &mut Rig, tab: &Tab, text: &str) {
    let update = if tab.editor.blocks().is_empty() {
        tab.editor.add_block(0, "a", text)
    } else {
        tab.editor.type_in(0, true, text)
    };
    rig.send(tab, update);
    rig.save();
}

#[test]
fn a_quiet_room_wakes_up_only_to_show_that_it_is_there() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    assert_eq!(rig.room.next_deadline(), Some(rig.now + 20 * SECOND));
    rig.wait(60 * SECOND);
    let frames = rig.take(ana.peer);
    assert_eq!(logs(&frames).len(), 3);
    assert_eq!(frames.len(), 3);
    assert!(rig.said.is_empty());
}

#[test]
fn people_are_told_when_their_edits_wait() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "text");
    rig.send(&ana, update);
    let batch = rig.freeze();
    rig.wait(Duration::from_millis(1_999));
    assert!(rig.take(ana.peer).is_empty());
    rig.wait(Duration::from_millis(1));
    assert_eq!(
        messages(&rig.take(ana.peer)),
        [storage(StorageState::Degraded)]
    );
    // Also whoever comes now.
    let bob = Tab::new(2, 2);
    rig.reserve(&bob);
    rig.input(Input::Saved(batch.ended(SaveResult::Unclear)));
    rig.wait(SECOND);
    assert!(rig.take(ana.peer).is_empty());
    rig.save();
    assert_eq!(messages(&rig.take(ana.peer)), [storage(StorageState::Ok)]);
}

#[test]
fn people_are_told_at_once_when_the_server_cannot_store() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    rig.input(Input::Storage(StorageState::Degraded));
    assert_eq!(
        messages(&rig.take(ana.peer)),
        [storage(StorageState::Degraded)]
    );
    let bob = Tab::new(2, 2);
    rig.reserve(&bob);
    rig.enter(&bob, zettel_api::AccessLevel::Edit);
    assert_eq!(
        messages(&rig.take(bob.peer)).last(),
        Some(&storage(StorageState::Degraded))
    );
    rig.input(Input::Storage(StorageState::Ok));
    assert_eq!(messages(&rig.take(ana.peer)), [storage(StorageState::Ok)]);
}

#[test]
fn settling_waits_for_a_pause_but_not_for_long() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    type_and_save(&mut rig, &ana, "x");
    rig.wait(Duration::from_millis(999));
    assert!(wishes(&mut rig).is_empty());
    rig.wait(Duration::from_millis(1));
    let wish = SettleWish {
        through: LogSeq::new(1),
        snapshot: false,
        revision: true,
    };
    assert_eq!(wishes(&mut rig), [wish]);

    // One job at a time, and during steady typing one in ten seconds.
    for _ in 0..40 {
        type_and_save(&mut rig, &ana, "y");
        rig.wait(SECOND / 2);
    }
    assert!(wishes(&mut rig).is_empty(), "the first is still running");
    settled(&mut rig, SnapshotNews::None);
    let mut count = 0;
    for _ in 0..60 {
        type_and_save(&mut rig, &ana, "z");
        rig.wait(SECOND / 2);
        for wish in wishes(&mut rig) {
            assert!(!wish.revision, "the last one is not old enough");
            settled(&mut rig, SnapshotNews::None);
            count += 1;
        }
    }
    assert!((3..=4).contains(&count), "{count}");
}

#[test]
fn a_job_that_failed_is_tried_again_later() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    type_and_save(&mut rig, &ana, "x");
    rig.wait(SECOND);
    assert_eq!(wishes(&mut rig).len(), 1);
    rig.settled(SettleNews::Failed);
    rig.wait(9 * SECOND);
    assert!(wishes(&mut rig).is_empty());
    rig.wait(SECOND);
    assert_eq!(wishes(&mut rig).len(), 1);
}

#[test]
fn a_snapshot_is_due_when_the_log_is_long() {
    let policy = Policy {
        snapshot_log_rows: 3,
        ..Policy::default()
    };
    let mut rig = Rig::with(Db::new(), policy);
    let ana = rig.join(1, 1);
    let mut snapshots = Vec::new();
    for _ in 0..8 {
        type_and_save(&mut rig, &ana, "x");
        rig.wait(SECOND);
        let wish = wishes(&mut rig).remove(0);
        snapshots.push(wish.snapshot);
        let stored = SnapshotNews::Stored { bytes: 100 };
        settled(
            &mut rig,
            if wish.snapshot {
                stored
            } else {
                SnapshotNews::None
            },
        );
    }
    let expected = [false, false, false, true, false, false, false, true];
    assert_eq!(snapshots, expected);
}

#[test]
fn an_empty_room_settles_completely_and_then_goes() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "text");
    rig.send(&ana, update);
    rig.input(Input::Leave(ana.peer));
    // Never with something unsaved, however long that takes.
    rig.wait(Duration::from_mins(10));
    assert!(!rig.said.iter().any(|said| matches!(said, Output::Evict)));
    rig.save();
    let wish = SettleWish {
        through: LogSeq::new(1),
        snapshot: true,
        revision: true,
    };
    assert_eq!(wishes(&mut rig), [wish]);
    rig.wait(Duration::from_mins(4));
    assert!(rig.said.is_empty());
    settled(&mut rig, SnapshotNews::Stored { bytes: 100 });
    assert!(matches!(rig.said[..], [Output::Evict]));

    // Somebody was faster. The room goes on, and says it again when they have left.
    rig.said.clear();
    let bob = rig.join(2, 2);
    rig.wait(Duration::from_mins(10));
    rig.input(Input::Leave(bob.peer));
    rig.wait(59 * SECOND);
    assert!(rig.said.is_empty());
    rig.wait(SECOND);
    assert!(matches!(rig.said[..], [Output::Evict]));
}

#[test]
fn a_loaded_room_knows_what_is_left_to_settle() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    type_and_save(&mut rig, &ana, "x");
    let mut db = rig.db;
    let mut rig = Rig::with(db.clone(), Policy::default());
    rig.wait(SECOND);
    assert_eq!(wishes(&mut rig).len(), 1);
    (db.projected, db.revised) = (1, Some(1));
    db.compact();
    let mut rig = Rig::with(db, Policy::default());
    rig.wait(60 * SECOND);
    assert!(matches!(rig.said[..], [Output::Evict]));
}

/// A page is loaded before the first socket has its place, so for a moment every room is empty.
#[test]
fn opening_a_page_is_no_reason_to_make_a_snapshot() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    type_and_save(&mut rig, &ana, "x");
    let mut db = rig.db;
    (db.projected, db.revised) = (1, Some(1));
    let mut rig = Rig::with(db, Policy::default());
    rig.wait(SECOND / 2);
    rig.input(Input::Deadline);
    let bob = rig.join(2, 2);
    rig.wait(10 * SECOND);
    assert!(wishes(&mut rig).is_empty());
    rig.input(Input::Leave(bob.peer));
    assert_eq!(wishes(&mut rig).len(), 1);
}

/// A program that has written a page may look for its words next. With people there it is one of them, and they are not
/// interrupted more often for it.
#[test]
fn an_edit_of_the_server_is_settled_at_once_if_nobody_is_there() {
    let mut rig = Rig::new();
    append(&mut rig, 1, "one");
    assert!(wishes(&mut rig).is_empty(), "it is not stored yet");
    rig.save();
    let through = |wishes: Vec<SettleWish>| wishes.iter().map(|it| it.through).collect::<Vec<_>>();
    assert_eq!(through(wishes(&mut rig)), [LogSeq::new(1)]);
    // One job at a time, and the next one as soon as that has ended.
    append(&mut rig, 2, "two");
    rig.save();
    assert!(wishes(&mut rig).is_empty());
    settled(&mut rig, SnapshotNews::Stored { bytes: 100 });
    assert_eq!(through(wishes(&mut rig)), [LogSeq::new(2)]);
    settled(&mut rig, SnapshotNews::Stored { bytes: 100 });

    let ana = rig.join(1, 1);
    append(&mut rig, 3, "three");
    rig.save();
    rig.wait(Duration::from_millis(999));
    assert!(wishes(&mut rig).is_empty());
    rig.wait(Duration::from_millis(1));
    assert_eq!(through(wishes(&mut rig)), [LogSeq::new(3)]);
    // What has failed waits as before, whoever writes.
    rig.settled(SettleNews::Failed);
    rig.input(Input::Leave(ana.peer));
    append(&mut rig, 4, "four");
    rig.save();
    assert!(wishes(&mut rig).is_empty());
    rig.wait(10 * SECOND);
    assert_eq!(through(wishes(&mut rig)), [LogSeq::new(4)]);
}

#[test]
fn a_batch_that_nobody_hears_of_again_does_not_block_the_page() {
    let is_lost = |rig: &Rig| rig.said.iter().any(|said| matches!(said, Output::SaveLost));
    // The commit may have happened or not. Neither may do any harm.
    for is_stored in [false, true] {
        let mut rig = Rig::new();
        let ana = rig.join(1, 1);
        let update = ana.editor.add_block(0, "a", "one");
        rig.send(&ana, update);
        let lost = rig.freeze();
        let update = ana.editor.type_in(0, true, " two");
        rig.send(&ana, update);
        if is_stored {
            assert_eq!(rig.db.save(&lost, rig.db.epoch), SaveResult::Saved);
        }
        // A saver that is only slow is not disturbed.
        rig.wait(25 * SECOND);
        assert!(!is_lost(&rig) && rig.room.slot().freeze(rig.now).is_none());
        rig.said.clear();
        rig.wait(25 * SECOND);
        assert!(is_lost(&rig));
        assert!(rig.said.iter().any(|said| matches!(said, Output::Ready)));
        assert!(rig.closed.is_empty(), "nobody has to join again");
        rig.save_all();
        assert_eq!(rig.text(), ["one two"]);
        assert_eq!(logs(&rig.take(ana.peer)).last().unwrap().received, 2);
        assert_eq!(rig.db.last(), 2);
    }
}

/// Also when everybody has left. Then nothing else would wake the room.
#[test]
fn a_lost_batch_is_noticed_in_an_empty_room() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "one");
    rig.send(&ana, update);
    rig.input(Input::Leave(ana.peer));
    rig.wait(Duration::from_mins(5));
    drop(rig.freeze());
    rig.wait(Duration::from_mins(1));
    rig.save();
    assert_eq!(rig.text(), ["one"]);
}

#[test]
fn a_job_that_nobody_hears_of_again_does_not_keep_the_room() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    rig.wait(SECOND);
    type_and_save(&mut rig, &ana, "x");
    rig.input(Input::Leave(ana.peer));
    let lost = wishes(&mut rig).remove(0);
    rig.wait(Duration::from_mins(4));
    assert!(wishes(&mut rig).is_empty());
    rig.wait(Duration::from_mins(2));
    let next = wishes(&mut rig).remove(0);
    assert_eq!(next, lost);
    settled(&mut rig, SnapshotNews::Stored { bytes: 100 });
    rig.wait(Duration::from_mins(2));
    assert!(rig.said.iter().any(|said| matches!(said, Output::Evict)));
}

#[test]
fn late_news_of_a_job_that_was_given_up_are_not_about_the_next() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    rig.wait(SECOND);
    type_and_save(&mut rig, &ana, "x");
    rig.wait(SECOND);
    let first = wishes(&mut rig).remove(0);
    type_and_save(&mut rig, &ana, "y");
    rig.wait(Duration::from_mins(6));
    let second = wishes(&mut rig).remove(0);
    assert_ne!(first, second);
    let done = SettleNews::Done(SnapshotNews::None);
    rig.input(Input::Settled(first, done));
    rig.input(Input::Settled(second, SettleNews::Failed));
    rig.wait(11 * SECOND);
    assert_eq!(
        wishes(&mut rig),
        [second],
        "nothing has settled the second edit"
    );
}

/// Somebody else needs the memory. It does not wait for the minute, nor for what is made in the background.
#[test]
fn a_room_may_go_as_soon_as_nobody_is_there_and_everything_is_saved() {
    let mut rig = Rig::new();
    assert!(rig.room.may_go() && rig.room.is_settled());
    let ana = rig.join(1, 1);
    assert!(!rig.room.may_go());
    rig.send(&ana, ana.editor.add_block(0, "a", "x"));
    rig.input(Input::Leave(ana.peer));
    assert!(!rig.room.may_go(), "it is not saved");
    rig.save_all();
    assert!(rig.room.may_go() && !rig.room.is_settled());
}
