//! Who is there, and where their cursor is.

use std::time::Duration;

use serde_json::{Value as Json, json};
use zettel_api::PresentPerson;
use zettel_collab::Input;
use zettel_collab::frames::ClientFrame;
use zettel_doc::engine::{AwarenessEntry, AwarenessUpdate};

use crate::support::person;
use crate::support::rig::{Rig, Tab, cursors};

const AWHILE: Duration = Duration::from_millis(100);

/// The cursors that came for a socket: whose, and where.
fn seen(rig: &mut Rig, tab: &Tab) -> Vec<Vec<(u64, Json)>> {
    let entry = |entry: &AwarenessEntry| {
        let state = entry
            .state()
            .map(|state| serde_json::from_str::<Json>(state).unwrap());
        (
            entry.client().get(),
            state.map_or(Json::Null, |state| state["cursor"].clone()),
        )
    };
    let updates = cursors(&rig.take(tab.peer));
    updates
        .iter()
        .map(|entries| entries.iter().map(entry).collect())
        .collect()
}

#[test]
fn two_tabs_of_one_person_are_two_cursors() {
    let mut rig = Rig::new();
    let (one, two, bob) = (rig.join(1, 1), rig.join(2, 1), rig.join(3, 2));
    rig.cursor(&one, 1, Some(r#"{"cursor":1}"#));
    rig.cursor(&two, 1, Some(r#"{"cursor":2}"#));
    rig.wait(AWHILE);
    let all: Vec<_> = seen(&mut rig, &bob).concat();
    assert_eq!(all, [(1, json!(1)), (2, json!(2))]);
    // Nobody is told about themselves.
    assert_eq!(seen(&mut rig, &one).concat(), [(2, json!(2))]);
    assert_eq!(seen(&mut rig, &two).concat(), [(1, json!(1))]);
}

#[test]
fn a_browser_speaks_only_for_itself_and_does_not_say_who_it_is() {
    let mut rig = Rig::new();
    let (ana, bob) = (rig.join(1, 1), rig.join(2, 2));
    let lie = r#"{"cursor":{"at":1},"user":{"name":"Bob"},"more":"x"}"#;
    let entry = |id, state: &str| AwarenessEntry::new(id, 9, Some(state.to_owned())).unwrap();
    let entries = vec![entry(ana.id, lie), entry(bob.id, lie)];
    let frame = ClientFrame::Awareness(AwarenessUpdate { entries }).encode();
    rig.frame(&ana, frame);
    let cursors = cursors(&rig.take(bob.peer)).concat();
    assert_eq!(cursors.len(), 1);
    assert_eq!(cursors[0].client(), ana.id);
    let mut state: Json = serde_json::from_str(cursors[0].state().unwrap()).unwrap();
    let user: PresentPerson = serde_json::from_value(state["user"].take()).unwrap();
    assert_eq!(user, person(1));
    assert_eq!(state, json!({ "cursor": { "at": 1 }, "user": null }));
}

#[test]
fn a_cursor_waits_for_the_text_it_is_in() {
    let mut rig = Rig::new();
    let (ana, bob) = (rig.join(1, 1), rig.join(2, 2));
    let update = ana.editor.add_block(0, "a", "one");
    rig.send(&ana, update);
    rig.cursor(&ana, 1, Some(r#"{"cursor":"after one"}"#));
    rig.wait(Duration::from_secs(1));
    assert!(seen(&mut rig, &bob).is_empty());

    // She types on. Bob still sees her cursor move with what is stored.
    let batch = rig.freeze();
    for (clock, word) in [(2, "two"), (3, "three")] {
        let update = ana.editor.type_in(0, true, word);
        rig.send(&ana, update);
        let state = json!({ "cursor": format!("after {word}") }).to_string();
        rig.cursor(&ana, clock, Some(&state));
    }
    let result = rig.db.save(&batch, rig.db.epoch);
    rig.input(Input::Saved(batch.ended(result)));
    assert_eq!(seen(&mut rig, &bob), [[(1, json!("after one"))]]);
    rig.save();
    rig.wait(AWHILE);
    assert_eq!(seen(&mut rig, &bob), [[(1, json!("after three"))]]);

    // Of others' unsaved text she knows nothing, so hers does not wait for it.
    let update = bob.editor.add_block(0, "b", "by Bob");
    rig.send(&bob, update);
    rig.wait(AWHILE);
    rig.cursor(&ana, 4, Some(r#"{"cursor":"moved"}"#));
    assert_eq!(seen(&mut rig, &bob), [[(1, json!("moved"))]]);
}

#[test]
fn there_is_at_most_one_message_in_a_tenth_of_a_second() {
    let mut rig = Rig::new();
    let (ana, bob) = (rig.join(1, 1), rig.join(2, 2));
    for clock in 1..=100 {
        rig.cursor(&ana, clock, Some(&json!({ "cursor": clock }).to_string()));
        rig.wait(Duration::from_millis(10));
    }
    rig.wait(AWHILE);
    let seen = seen(&mut rig, &bob);
    assert!((9..=11).contains(&seen.len()), "{seen:?}");
    assert_eq!(seen.last().unwrap(), &[(1, json!(100))]);
}

#[test]
fn whoever_leaves_is_gone_and_whoever_comes_sees_everybody() {
    let mut rig = Rig::new();
    let (ana, bob) = (rig.join(1, 1), rig.join(2, 2));
    rig.cursor(&ana, 1, Some(r#"{"cursor":1}"#));
    rig.wait(AWHILE);
    rig.take(bob.peer);
    let cleo = Tab::new(3, 3);
    rig.reserve(&cleo);
    rig.enter(&cleo, zettel_api::AccessLevel::View);
    assert_eq!(seen(&mut rig, &cleo), [[(1, json!(1))]]);
    rig.input(Input::Leave(ana.peer));
    rig.wait(AWHILE);
    for tab in [&bob, &cleo] {
        let gone = cursors(&rig.take(tab.peer)).concat();
        assert_eq!(gone.len(), 1);
        assert_eq!((gone[0].client(), gone[0].state()), (ana.id, None));
    }
}

#[test]
fn a_page_that_is_only_prefetched_shows_nobody() {
    let mut rig = Rig::new();
    let (ana, bob) = (rig.join(1, 1), rig.join(2, 2));
    rig.wait(Duration::from_secs(1));
    rig.input(Input::Leave(ana.peer));
    rig.wait(Duration::from_secs(1));
    assert!(seen(&mut rig, &bob).is_empty());
}

#[test]
fn a_cursor_that_waits_for_its_text_goes_with_its_owner() {
    let mut rig = Rig::new();
    let (ana, bob) = (rig.join(1, 1), rig.join(2, 2));
    let update = ana.editor.add_block(0, "a", "one");
    rig.send(&ana, update);
    rig.cursor(&ana, 1, Some(r#"{"cursor":1}"#));
    rig.input(Input::Leave(ana.peer));
    rig.save();
    rig.wait(Duration::from_secs(1));
    assert!(seen(&mut rig, &bob).is_empty());
}

/// Everybody gets each one, so a large one is multiplied.
#[test]
fn what_is_larger_than_a_cursor_is_none() {
    let mut rig = Rig::new();
    let (ana, bob) = (rig.join(1, 1), rig.join(2, 2));
    let large = json!({ "cursor": "x".repeat(1_100) }).to_string();
    rig.cursor(&ana, 1, Some(&large));
    rig.wait(AWHILE);
    assert!(seen(&mut rig, &bob).is_empty());
    let cursor = json!({ "cursor": "x".repeat(1_000) }).to_string();
    rig.cursor(&ana, 2, Some(&cursor));
    rig.wait(AWHILE);
    assert_eq!(seen(&mut rig, &bob).len(), 1);
}
