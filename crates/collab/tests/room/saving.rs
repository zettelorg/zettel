//! Taking edits, storing them, and telling everybody.

use zettel_api::{AccessLevel, EditRefusal, PageServerMessage};
use zettel_collab::frames::ClientFrame;
use zettel_collab::{
    Allowance, CloseReason, Input, OriginalUpdate, Output, PeerId, Policy, SaveResult,
};

use crate::support::account;
use crate::support::db::Db;
use crate::support::editor::Editor;
use crate::support::rig::{Rig, Tab, logs, messages, received};

fn refused(first: u32, reason: EditRefusal) -> PageServerMessage {
    PageServerMessage::Refused { first, reason }
}

#[test]
fn nobody_hears_of_an_edit_before_it_is_stored() {
    let mut rig = Rig::new();
    let mut ana = rig.join(1, 1);
    let mut bob = rig.join(2, 2);
    let update = ana.editor.add_block(0, "a", "hello");
    rig.send(&ana, update.clone());
    let batch = rig.freeze();
    assert!(rig.take(ana.peer).is_empty() && rig.take(bob.peer).is_empty());
    rig.input(Input::Saved(batch.ended(SaveResult::Failed)));
    assert!(rig.take(ana.peer).is_empty() && rig.take(bob.peer).is_empty());

    rig.save();
    let to_ana = rig.read(&mut ana);
    assert_eq!(
        (received(&to_ana), logs(&to_ana)[0].entries.len()),
        (Some(1), 0)
    );
    let to_bob = rig.read(&mut bob);
    assert_eq!(received(&to_bob), Some(0));
    // The very bytes that she sent.
    assert_eq!(logs(&to_bob)[0].entries[0].as_bytes(), update);
    assert_eq!(rig.db.owners.get(&ana.id), Some(&account(1)));
}

#[test]
fn an_outcome_that_comes_twice_confirms_nothing_new() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "one");
    rig.send(&ana, update);
    let batch = rig.freeze();
    let result = rig.db.save(&batch, rig.db.epoch);
    rig.input(Input::Saved(batch.ended(result)));
    assert_eq!(received(&rig.take(ana.peer)), Some(1));
    let update = ana.editor.type_in(0, true, " two");
    rig.send(&ana, update);
    rig.input(Input::Saved(batch.ended(result)));
    assert!(rig.take(ana.peer).is_empty());
    assert!(rig.has_unsaved());
}

/// The whole rule about refusing, for an update that comes between good ones.
fn refuses(rig: &mut Rig, bad: Vec<u8>, reason: EditRefusal, closes: Option<CloseReason>) {
    let ana = rig.join(1, 1);
    let bob = rig.join(2, 2);
    let first = ana.editor.add_block(0, "a", "good");
    rig.send(&ana, first);
    let last = ana.editor.add_block(1, "b", "good too, and too late");
    rig.send(&ana, bad);
    rig.send(&ana, last);
    let to_ana = rig.take(ana.peer);
    assert_eq!(messages(&to_ana), [refused(2, reason)]);
    assert_eq!(rig.why_closed(&ana), closes);
    rig.save_all();
    assert_eq!(rig.text(), ["good"]);
    if closes.is_none() {
        assert_eq!(received(&rig.take(ana.peer)), Some(1));
    }
    // Nobody else notices.
    assert_eq!(rig.why_closed(&bob), None);
    assert_eq!(messages(&rig.take(bob.peer)), []);
}

#[test]
fn an_update_under_another_id_is_refused() {
    let mut mallory = Editor::new(2);
    mallory.receive(&[0, 0]);
    let forged = mallory.add_block(0, "x", "in Bob's name");
    let invalid = EditRefusal::Invalid;
    refuses(&mut Rig::new(), forged, invalid, Some(CloseReason::Invalid));
}

#[test]
fn an_update_that_would_wait_for_others_is_refused() {
    // It builds on something that the page never had: a trap for whoever writes that later.
    let elsewhere = Editor::new(1);
    elsewhere.add_block(0, "a", "good");
    elsewhere.add_block(1, "x", "never sent");
    let trap = elsewhere.type_in(1, true, "!");
    let invalid = EditRefusal::Invalid;
    refuses(&mut Rig::new(), trap, invalid, Some(CloseReason::Invalid));
}

#[test]
fn bytes_that_are_no_update_are_refused() {
    let invalid = EditRefusal::Invalid;
    refuses(
        &mut Rig::new(),
        vec![9; 20],
        invalid,
        Some(CloseReason::Invalid),
    );
}

#[test]
fn an_update_that_is_too_large_is_refused() {
    let large = vec![0; (8 << 20) + 1];
    let reason = EditRefusal::UpdateTooLarge;
    refuses(&mut Rig::new(), large, reason, Some(CloseReason::TooLarge));
}

#[test]
fn a_reader_is_told_and_goes_on_reading() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let bob = rig.join(2, 2);
    let update = ana.editor.add_block(0, "a", "before");
    rig.send(&ana, update);
    // Whatever came before she lost the right is stored.
    let (peer, level) = (ana.peer, AccessLevel::View);
    rig.input(Input::Level { peer, level });
    let update = ana.editor.type_in(0, true, " after");
    rig.send(&ana, update);
    let update = ana.editor.type_in(0, true, " and more");
    rig.send(&ana, update);
    let told = [
        PageServerMessage::Level { level },
        refused(2, EditRefusal::NotAllowed),
    ];
    assert_eq!(messages(&rig.take(ana.peer)), told);
    rig.save_all();
    assert_eq!(rig.text(), ["before"]);
    assert_eq!(received(&rig.take(ana.peer)), Some(1));

    // She still reads what others write.
    let mut other = bob.editor;
    other.receive(&rig.db.rows[&1].data);
    let update = other.type_in(0, true, " by Bob");
    let bob = Tab {
        editor: other,
        ..bob
    };
    rig.send(&bob, update);
    rig.save();
    assert_eq!(logs(&rig.take(ana.peer))[0].entries.len(), 1);
}

/// Her edit was stored and she never heard of it. A refusal would say that it is not stored, and her
/// browser would show it as lost.
#[test]
fn somebody_who_joins_again_as_a_reader_hears_that_their_edit_is_stored() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "text");
    rig.send(&ana, update.clone());
    rig.save_all();
    let again = Tab {
        peer: PeerId(9),
        ..ana
    };
    rig.reserve(&again);
    rig.enter(&again, AccessLevel::View);
    rig.take(again.peer);
    rig.send(&again, update);
    assert_eq!(received(&rig.take(again.peer)), Some(1));
}

#[test]
fn what_the_room_has_is_not_refused_to_somebody_who_may_no_longer_edit() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let stored = ana.editor.add_block(0, "a", "before");
    rig.send(&ana, stored.clone());
    rig.save_all();
    let waiting = ana.editor.type_in(0, true, " and");
    rig.send(&ana, waiting.clone());
    let (peer, level) = (ana.peer, AccessLevel::View);
    rig.input(Input::Level { peer, level });
    rig.take(peer);

    // Both are confirmed when everything that the room has taken is stored, as for an editor.
    rig.send(&ana, stored);
    rig.send(&ana, waiting);
    assert!(rig.take(peer).is_empty());
    rig.save_all();
    assert_eq!(received(&rig.take(peer)), Some(4));

    // What the room does not have is refused as before, and counted from there.
    let new = ana.editor.type_in(0, true, " after");
    rig.send(&ana, new);
    let told = [refused(5, EditRefusal::NotAllowed)];
    assert_eq!(messages(&rig.take(peer)), told);
    rig.save_all();
    assert_eq!(rig.text(), ["before and"]);
}

/// Nobody repeats for ever because they may only read.
#[test]
fn a_reader_who_repeats_an_old_update_forever_is_turned_away() {
    let policy = Policy {
        repeated_updates: 3,
        ..Policy::default()
    };
    let mut rig = Rig::with(Db::new(), policy);
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "text");
    rig.send(&ana, update.clone());
    rig.save_all();
    let (peer, level) = (ana.peer, AccessLevel::View);
    rig.input(Input::Level { peer, level });
    for _ in 0..3 {
        rig.send(&ana, update.clone());
    }
    assert_eq!(rig.why_closed(&ana), None);
    rig.send(&ana, update);
    assert_eq!(rig.why_closed(&ana), Some(CloseReason::Busy));
}

#[test]
fn a_level_that_is_the_same_is_not_news() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let (peer, level) = (ana.peer, AccessLevel::Edit);
    rig.input(Input::Level { peer, level });
    assert!(rig.take(peer).is_empty());
}

#[test]
fn an_update_that_brings_nothing_new_waits_for_what_it_repeats() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "text");
    rig.send(&ana, update.clone());
    let again = Tab {
        peer: PeerId(9),
        ..ana
    };
    rig.reserve(&again);
    rig.enter(&again, AccessLevel::Edit);
    // The document that she joined with is not stored, so nothing can come yet.
    assert!(rig.take(again.peer).is_empty());
    rig.save();
    rig.take(again.peer);

    // Repeated while something else is unsaved: not confirmed before that is.
    let other = again.editor.type_in(0, true, "!");
    rig.send(&again, other);
    rig.send(&again, update.clone());
    assert!(rig.take(again.peer).is_empty());
    rig.save();
    assert_eq!(received(&rig.take(again.peer)), Some(2));
    // And at once when everything is stored.
    rig.send(&again, update);
    assert_eq!(received(&rig.take(again.peer)), Some(3));
    assert_eq!(rig.db.last(), 2);
}

#[test]
fn a_page_with_too_much_unsaved_turns_people_away() {
    let policy = Policy {
        share_bytes: 800,
        ..Policy::default()
    };
    let mut rig = Rig::with(Db::new(), policy);
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", &"x".repeat(200));
    rig.send(&ana, update);
    let update = ana.editor.type_in(0, true, &"y".repeat(200));
    rig.send(&ana, update);
    assert_eq!(rig.why_closed(&ana), Some(CloseReason::Busy));
    assert!(
        messages(&rig.take(ana.peer)).is_empty(),
        "she sends it again"
    );
    rig.save_all();
    assert_eq!(rig.text(), ["x".repeat(200)]);
}

#[test]
fn a_paused_account_reads_on_every_socket_and_nobody_else_is_paused() {
    let mut rig = Rig::new();
    let (one, two) = (rig.join(1, 1), rig.join(2, 1));
    let bob = rig.join(3, 2);
    let (account, allowance) = (account(1), Allowance::Reading);
    rig.input(Input::Allow { account, allowance });
    for tab in [&one, &two] {
        let update = tab.editor.add_block(0, "a", "no");
        rig.send(tab, update);
        let told = [refused(1, EditRefusal::Paused)];
        assert_eq!(messages(&rig.take(tab.peer)), told);
    }
    let update = bob.editor.add_block(0, "b", "yes");
    rig.send(&bob, update);
    rig.save();
    assert_eq!(rig.text(), ["yes"]);
    assert!(rig.closed.is_empty());
    // These sockets take nothing any more, so their browsers have to join again.
    let allowance = Allowance::Everything;
    rig.input(Input::Allow { account, allowance });
    let why = Some(CloseReason::Restarting);
    assert_eq!((rig.why_closed(&one), rig.why_closed(&two)), (why, why));
    assert_eq!(rig.why_closed(&bob), None);
    let three = rig.join(4, 1);
    let update = three.editor.add_block(0, "c", "yes again");
    rig.send(&three, update);
    assert!(rig.has_unsaved());
}

#[test]
fn without_new_ids_left_only_known_ones_write() {
    let mut rig = Rig::new();
    let known = rig.join(1, 1);
    let update = known.editor.add_block(0, "a", "text");
    rig.send(&known, update);
    let (account, allowance) = (account(1), Allowance::KnownClients);
    rig.input(Input::Allow { account, allowance });
    let new = rig.join(2, 1);
    let update = known.editor.type_in(0, true, "!");
    rig.send(&known, update);
    rig.save_all();
    assert_eq!(rig.text(), ["text!"]);
    rig.take(new.peer);
    let update = new.editor.add_block(0, "b", "no");
    rig.send(&new, update);
    let told = [refused(1, EditRefusal::Paused)];
    assert_eq!(messages(&rig.take(new.peer)), told);
    let clients = |said: &&Output| matches!(said, Output::NewClient(_));
    assert_eq!(rig.said.iter().filter(clients).count(), 1);
}

#[test]
fn what_somebody_sent_before_leaving_is_saved() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "the last words");
    rig.send(&ana, update.clone());
    rig.input(Input::Leave(ana.peer));
    // A frame that was on its way when the socket closed belongs to nobody.
    let update = ClientFrame::Update(OriginalUpdate::new(update.into()));
    let peer = ana.peer;
    rig.input(Input::Frame {
        peer,
        frame: update.encode(),
    });
    rig.save();
    assert_eq!(rig.text(), ["the last words"]);
    assert!(!rig.has_unsaved());
}

#[test]
fn a_page_that_is_gone_or_replaced_ends_the_room() {
    for (result, why) in [
        (SaveResult::Gone, CloseReason::Gone),
        (SaveResult::Replaced, CloseReason::StartedOver),
        (SaveResult::Damaged, CloseReason::Unreadable),
    ] {
        let mut rig = Rig::new();
        let ana = rig.join(1, 1);
        let update = ana.editor.add_block(0, "a", "text");
        rig.send(&ana, update);
        let batch = rig.freeze();
        rig.input(Input::Saved(batch.ended(result)));
        assert_eq!(rig.why_closed(&ana), Some(why));
        assert!(logs(&rig.take(ana.peer)).is_empty(), "never confirmed");
        assert!(
            rig.said
                .iter()
                .any(|said| matches!(said, Output::Over(of) if *of == why))
        );
        assert_eq!(rig.room.next_deadline(), None);
        let bob = Tab::new(2, 2);
        rig.reserve(&bob);
        assert_eq!(rig.why_closed(&bob), Some(CloseReason::Restarting));
    }
}

/// Such an update costs time and leaves no trace, so without a limit it could be sent forever.
#[test]
fn whoever_repeats_an_old_update_forever_is_turned_away() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let bob = rig.join(2, 2);
    let update = ana.editor.add_block(0, "a", "harmless");
    rig.send(&ana, update.clone());
    rig.save();
    let mut sent = 0;
    while rig.why_closed(&ana).is_none() {
        rig.send(&ana, update.clone());
        sent += 1;
        assert!(sent <= 1_001, "it never ends");
    }
    assert_eq!(rig.why_closed(&ana), Some(CloseReason::Busy));
    let bytes = update.len();
    let counted = |said: &&Output| matches!(said, Output::Repeated { account: who, bytes: of } if *who == account(1) && *of == bytes);
    assert_eq!(rig.said.iter().filter(counted).count(), sent);
    assert_eq!(rig.why_closed(&bob), None);
}

#[test]
fn a_large_old_update_may_be_repeated_less_often() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", &"x".repeat(4 << 20));
    rig.send(&ana, update.clone());
    rig.save();
    for _ in 0..3 {
        rig.send(&ana, update.clone());
        assert_eq!(rig.why_closed(&ana), None);
    }
    rig.send(&ana, update);
    assert_eq!(rig.why_closed(&ana), Some(CloseReason::Busy));
}

/// The connection broke before anything was confirmed, so the browser sends all of it again.
#[test]
fn whoever_sends_their_own_edits_again_is_not_turned_away() {
    let mut rig = Rig::new();
    let mut ana = rig.join(1, 1);
    let mut unsettled = vec![ana.editor.add_block(0, "a", "text")];
    for number in 0..700 {
        unsettled.push(ana.editor.type_in(0, true, &format!(" {number}")));
    }
    for socket in 10..13 {
        for update in &unsettled {
            rig.send(&ana, update.clone());
        }
        rig.save_all();
        assert_eq!(rig.why_closed(&ana), None);
        assert_eq!(received(&rig.take(ana.peer)), Some(701));
        rig.input(Input::Leave(ana.peer));
        ana.peer = PeerId(socket);
        rig.reserve(&ana);
        rig.enter(&ana, AccessLevel::Edit);
    }
}

/// Two people who delete the same things all day repeat each other now and then.
#[test]
fn an_edit_makes_up_for_an_update_that_brought_nothing() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let old = ana.editor.add_block(0, "a", "text");
    rig.send(&ana, old.clone());
    for _ in 0..1_500 {
        rig.send(&ana, old.clone());
        let update = ana.editor.type_in(0, true, "x");
        rig.send(&ana, update);
    }
    assert_eq!(rig.why_closed(&ana), None);
}

/// It types faster than anybody can, without waiting for anything.
fn flood(rig: &mut Rig, tab: &Tab, updates: usize) {
    for _ in 0..updates {
        let update = tab.editor.type_in(0, true, "x");
        rig.send(tab, update);
    }
}

#[test]
fn a_flood_is_slowed_down_and_nobody_else_notices() {
    let mut rig = Rig::new();
    let mallory = rig.join(1, 66);
    let ana = rig.join(2, 1);
    let update = mallory.editor.add_block(0, "m", "m");
    rig.send(&mallory, update);
    let stops = |rig: &Rig| {
        let is_it =
            |said: &&Output| matches!(said, Output::StopReading(who) if *who == account(66));
        rig.said.iter().filter(is_it).count()
    };
    flood(&mut rig, &mallory, 498);
    assert_eq!(stops(&rig), 0);
    // As many as are on their way when the server stops reading.
    flood(&mut rig, &mallory, 300);
    assert_eq!(stops(&rig), 1);
    let update = ana.editor.add_block(0, "a", "by Ana");
    rig.send(&ana, update);
    assert_eq!(
        (rig.why_closed(&ana), rig.why_closed(&mallory)),
        (None, None)
    );
    // Hers is in the next save or the one after that.
    rig.save();
    if rig.has_unsaved() {
        rig.save();
    }
    assert_eq!(received(&rig.take(ana.peer)), Some(1));
    let again = |said: &Output| matches!(said, Output::ReadAgain(who) if *who == account(66));
    assert!(rig.said.iter().any(again));
    let others = |said: &Output| matches!(said, Output::StopReading(who) if *who == account(1));
    assert!(!rig.said.iter().any(others));
}

/// Whoever goes on although nobody reads any more has only a share, and what an update takes in memory
/// counts.
#[test]
fn small_updates_use_up_a_share_too() {
    let policy = Policy {
        share_bytes: 100_000,
        ..Policy::default()
    };
    let mut rig = Rig::with(Db::new(), policy);
    let mallory = rig.join(1, 66);
    let ana = rig.join(2, 1);
    let update = mallory.editor.add_block(0, "m", "m");
    rig.send(&mallory, update);
    flood(&mut rig, &mallory, 300);
    assert_eq!(rig.why_closed(&mallory), Some(CloseReason::Busy));
    let update = ana.editor.add_block(0, "a", "by Ana");
    rig.send(&ana, update);
    assert_eq!(rig.why_closed(&ana), None);
}

/// The browser would think that it can type, and nothing would arrive.
#[test]
fn whoever_was_refused_joins_again_when_they_may_edit_again() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let (peer, level) = (ana.peer, AccessLevel::View);
    rig.input(Input::Level { peer, level });
    let update = ana.editor.add_block(0, "a", "no");
    rig.send(&ana, update);
    assert_eq!(rig.why_closed(&ana), None);
    rig.take(peer);
    let level = AccessLevel::Edit;
    rig.input(Input::Level { peer, level });
    assert_eq!(rig.why_closed(&ana), Some(CloseReason::Restarting));
    assert!(messages(&rig.take(peer)).is_empty());
}

/// A stored entry that is sent again needs no room.
#[test]
fn a_full_page_confirms_what_it_has() {
    let mut document = crate::support::config();
    document.limits.document_bytes = 500;
    let mut settings = crate::support::settings(Policy::default());
    settings.document = document;
    let mut rig: Rig = Rig::with_settings(Db::new(), settings);
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", &"x".repeat(400));
    rig.send(&ana, update.clone());
    rig.save();
    rig.send(&ana, update);
    assert_eq!(received(&rig.take(ana.peer)), Some(2));
    assert_eq!(rig.why_closed(&ana), None);
}

#[test]
fn the_server_knows_what_takes_long() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let frame = |update: Vec<u8>| Input::Frame {
        peer: PeerId(1),
        frame: ClientFrame::Update(OriginalUpdate::new(update.into())).encode(),
    };
    let update = ana.editor.add_blocks(1_000, "a line of text");
    rig.send(&ana, update);
    // Typing does not, and that is nearly everything.
    let typed = frame(ana.editor.type_in(0, true, "x"));
    assert!(!rig.room.is_costly(&typed));
    let deleted = frame(ana.editor.kill_without_naming(0));
    assert!(rig.room.is_costly(&deleted));
    assert!(
        !Rig::new().room.is_costly(&deleted),
        "there is nothing to delete"
    );
    assert!(rig.room.is_costly(&frame(vec![0; 100_000])));
    assert!(!rig.room.is_costly(&Input::Leave(PeerId(1))));
}
