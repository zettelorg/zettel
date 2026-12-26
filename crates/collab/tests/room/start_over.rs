//! A new document for a page.

use std::time::Duration;

use zettel_api::{AccessLevel, BodyPoint, PageServerMessage};
use zettel_collab::{
    CloseReason, EditRefused, Input, Output, Policy, SettleNews, SnapshotNews, StartOverReason,
    StartOverResult, fresh_document,
};
use zettel_doc::engine::{
    AttrValue, Attributes, DocEngine, Edit, Element, MarkName, Node, OctoEngine, Stored, TextRun,
    Tree,
};

use crate::support::db::Db;
use crate::support::rig::{Rig, Tab, messages, received};
use crate::support::{client, config};

const SECOND: Duration = Duration::from_secs(1);
const VIEW: PageServerMessage = PageServerMessage::Level {
    level: AccessLevel::View,
};
const EDIT: PageServerMessage = PageServerMessage::Level {
    level: AccessLevel::Edit,
};

/// Two clients are many, and three are too many to wait.
fn small() -> Rig {
    let policy = Policy {
        many_clients: 1,
        too_many_clients: 3,
        ..Policy::default()
    };
    Rig::with(Db::new(), policy)
}

/// People who have all typed, and whose edits are stored.
fn typists(rig: &mut Rig, count: u64) -> Vec<Tab> {
    let mut tabs = Vec::new();
    for number in 1..=count {
        let tab = rig.join(number, number.into());
        let update = tab
            .editor
            .add_block(0, &format!("b{number}"), &format!("by {number}"));
        rig.send(&tab, update);
        rig.save();
        tabs.push(tab);
    }
    for tab in &mut tabs {
        rig.read(tab);
    }
    tabs
}

fn wishes<E>(rig: &Rig<E>) -> Vec<(StartOverReason, BodyPoint)> {
    let mut wishes = Vec::new();
    for said in &rig.said {
        if let Output::StartOver { reason, from } = said {
            wishes.push((*reason, *from));
        }
    }
    wishes
}

fn end(rig: &mut Rig, result: StartOverResult) {
    rig.input(Input::StartedOver(result));
}

/// Carries out the wish.
fn start_over(rig: &mut Rig) {
    let (_, from) = wishes(rig)[0];
    let tree = rig.db.document().tree().unwrap();
    let snapshot = fresh_document::<OctoEngine>(&tree, client(88), config()).unwrap();
    assert!(rig.db.start_over(from, snapshot));
    end(rig, StartOverResult::Done);
}

#[test]
fn a_page_that_nobody_is_on_starts_over() {
    let mut rig = small();
    let tabs = typists(&mut rig, 2);
    rig.wait(60 * SECOND);
    assert!(wishes(&rig).is_empty(), "people are there, and it can wait");
    for tab in &tabs {
        rig.input(Input::Leave(tab.peer));
    }
    assert_eq!(
        wishes(&rig),
        [(StartOverReason::ManyClients, rig.db.point(2))]
    );
    let before = rig.text();
    start_over(&mut rig);
    assert_eq!(rig.text(), before);
    assert!(rig.said.iter().any(|said| matches!(said, Output::Evict)));
}

#[test]
fn with_people_there_it_waits_for_two_quiet_seconds() {
    let mut rig = small();
    let tabs = typists(&mut rig, 3);
    for _ in 0..10 {
        let update = tabs[0].editor.type_in(0, true, "x");
        rig.send(&tabs[0], update);
        rig.save();
        rig.wait(SECOND);
    }
    assert!(messages(&rig.take(tabs[1].peer)).is_empty());
    rig.wait(SECOND);
    assert_eq!(messages(&rig.take(tabs[1].peer)), [VIEW]);
}

#[test]
fn it_does_not_wait_longer_than_ten_minutes() {
    let mut rig = small();
    let tabs = typists(&mut rig, 3);
    for _ in 0..599 {
        let update = tabs[0].editor.type_in(0, true, "x");
        rig.send(&tabs[0], update);
        rig.save();
        rig.wait(SECOND);
    }
    assert!(!messages(&rig.take(tabs[1].peer)).contains(&VIEW));
    let update = tabs[0].editor.type_in(0, true, "x");
    rig.send(&tabs[0], update);
    rig.wait(SECOND);
    // Not at a moment when something is unsaved.
    assert!(!messages(&rig.take(tabs[1].peer)).contains(&VIEW));
    rig.save();
    assert!(messages(&rig.take(tabs[1].peer)).contains(&VIEW));
}

#[test]
fn whoever_was_only_typing_loses_nothing_and_is_offered_no_copy() {
    let mut rig = small();
    let mut tabs = typists(&mut rig, 3);
    let before = received(&rig.take(tabs[0].peer)).unwrap_or(1);
    rig.wait(2 * SECOND);
    assert!(messages(&rig.read(&mut tabs[0])).contains(&VIEW));
    // This was on its way when she was told.
    let update = tabs[0].editor.type_in(0, true, " the last word");
    rig.send(&tabs[0], update);
    rig.wait(SECOND);
    assert!(wishes(&rig).is_empty(), "it is not stored yet");
    rig.save();
    // Everything that she sent is confirmed before the socket closes.
    assert_eq!(received(&rig.take(tabs[0].peer)), Some(before + 1));
    assert_eq!(wishes(&rig).len(), 1);
    start_over(&mut rig);
    for tab in &tabs {
        assert_eq!(rig.why_closed(tab), Some(CloseReason::StartedOver));
    }
    assert!(rig.text().concat().contains("the last word"));
    assert_eq!(rig.db.generation.get(), 2);
}

#[test]
fn an_edit_that_comes_too_late_is_neither_taken_nor_confirmed() {
    let mut rig = small();
    let mut tabs = typists(&mut rig, 3);
    rig.wait(3 * SECOND);
    let point = wishes(&rig)[0].1;
    rig.read(&mut tabs[0]);
    let update = tabs[0].editor.type_in(0, true, " too late");
    rig.send(&tabs[0], update.clone());
    crate::edits::append(&mut rig, 1, "too late as well");
    let busy = |said: &Output| {
        matches!(
            said,
            Output::Answer {
                result: Err(EditRefused::Busy),
                ..
            }
        )
    };
    assert!(rig.said.iter().any(busy));
    assert!(!rig.has_unsaved());
    assert_eq!(rig.room.stored(), point);
    assert!(rig.take(tabs[0].peer).is_empty());

    // If the page keeps its document, she joins again and sends it once more.
    end(&mut rig, StartOverResult::NotNow);
    assert_eq!(rig.closed, [(tabs[0].peer, CloseReason::Restarting)]);
    assert_eq!(messages(&rig.take(tabs[1].peer)).last(), Some(&EDIT));
    let mut again = Tab::new(9, 1);
    (again.id, again.editor) = (tabs[0].id, tabs.remove(0).editor);
    rig.reserve(&again);
    rig.enter(&again, AccessLevel::Edit);
    rig.send(&again, update);
    rig.save();
    assert_eq!(received(&rig.take(again.peer)), Some(1));
    // It does not try again at once.
    rig.wait(5 * SECOND);
    assert_eq!(wishes(&rig).len(), 1);
}

#[test]
fn whoever_joins_meanwhile_can_only_read() {
    let mut rig = small();
    typists(&mut rig, 3);
    rig.wait(2 * SECOND);
    let bob = Tab::new(20, 20);
    rig.reserve(&bob);
    rig.enter(&bob, AccessLevel::Edit);
    let level = AccessLevel::View;
    assert_eq!(
        messages(&rig.take(bob.peer)),
        [PageServerMessage::Ready { level }]
    );
    // A change of access in the middle changes nothing that is seen.
    let (peer, level) = (bob.peer, AccessLevel::Full);
    rig.input(Input::Level { peer, level });
    assert!(rig.take(bob.peer).is_empty());
    rig.wait(SECOND);
    end(&mut rig, StartOverResult::NotNow);
    assert_eq!(
        messages(&rig.take(bob.peer)),
        [PageServerMessage::Level { level }]
    );
}

/// Refuses every snapshot that the room wishes for.
fn without_snapshot(result: StartOverResult) -> (Rig, Tab) {
    let policy = Policy {
        snapshot_log_bytes: 100,
        long_log_bytes: 400,
        ..Policy::default()
    };
    let mut rig = Rig::with(Db::new(), policy);
    let ana = rig.join(1, 1);
    let mut refused = 0;
    for index in 0..30 {
        let update = ana.editor.add_block(index, "b", "a line of text");
        rig.send(&ana, update);
        rig.save();
        rig.wait(SECOND);
        for said in std::mem::take(&mut rig.said) {
            assert!(!matches!(said, Output::StartOver { .. }));
            if let Output::Settle(wish) = said {
                refused += usize::from(wish.snapshot);
                let refusal = SnapshotNews::Refused;
                let news = if wish.snapshot {
                    refusal
                } else {
                    SnapshotNews::None
                };
                rig.input(Input::Settled(SettleNews::Done(news)));
            }
        }
    }
    assert_eq!(refused, 2, "after the second there is no use in trying");
    rig.wait(3 * SECOND);
    let reason = StartOverReason::NoSnapshot;
    assert_eq!(wishes(&rig), [(reason, rig.db.point(30))]);
    end(&mut rig, result);
    (rig, ana)
}

#[test]
fn a_page_without_a_snapshot_starts_over() {
    let (rig, ana) = without_snapshot(StartOverResult::Done);
    assert_eq!(rig.why_closed(&ana), Some(CloseReason::StartedOver));
}

#[test]
fn a_page_that_cannot_even_start_over_is_unreadable() {
    let (rig, ana) = without_snapshot(StartOverResult::Impossible);
    assert_eq!(rig.why_closed(&ana), Some(CloseReason::Unreadable));
}

#[test]
fn stopping_saves_and_confirms_everything_and_then_closes() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "in time");
    rig.send(&ana, update);
    rig.input(Input::Stop);
    let update = ana.editor.type_in(0, true, " too late");
    rig.send(&ana, update);
    assert!(rig.closed.is_empty());
    rig.save();
    assert_eq!(received(&rig.take(ana.peer)), Some(1));
    assert_eq!(rig.why_closed(&ana), Some(CloseReason::Stopping));
    assert_eq!(rig.text(), ["in time"]);
}

#[test]
fn a_new_document_has_the_same_content() {
    let href = Attributes::from([("href".to_owned(), AttrValue::from("https://example.org"))]);
    let link = MarkName::plain("link");
    let run = TextRun::new("a link").with_mark(link, href);
    let table = Element::new("table").with_attribute("id", "t").with_child(
        Element::new("tableRow").with_child(
            Element::new("tableCell")
                .with_attribute("colspan", 2)
                .with_child(TextRun::new("cell")),
        ),
    );
    let nodes: Vec<Node> = vec![
        Element::new("textBlock")
            .with_attribute("id", "a")
            .with_attribute("indent", 3)
            .with_child(run)
            .into(),
        table.into(),
        Element::new("fromTheFuture")
            .with_attribute("x", true)
            .into(),
    ];
    let mut old = OctoEngine::create(client(1), config()).unwrap();
    old.edit(
        old.revision(),
        &Edit::ReplaceAll {
            nodes: nodes.clone(),
        },
    )
    .unwrap();
    let tree = old.tree().unwrap();
    let load = |snapshot: &[u8]| {
        let stored = Stored {
            snapshot: Some(snapshot),
            log: Vec::new(),
        };
        OctoEngine::load(client(3), &stored, config()).unwrap()
    };
    let new = fresh_document::<OctoEngine>(&tree, client(2), config()).unwrap();
    let new = load(new.as_bytes());
    assert_eq!(new.tree().unwrap(), tree);
    assert_eq!(new.clients(), 1);

    // What no editor can show is left out, wherever it is.
    let mut foreign = nodes;
    foreign.insert(1, Node::Foreign);
    if let Node::Element(block) = &mut foreign[0] {
        block.children.push(Node::Foreign);
    }
    let foreign = Tree::from(foreign);
    let new = fresh_document::<OctoEngine>(&foreign, client(2), config()).unwrap();
    assert_eq!(load(new.as_bytes()).tree().unwrap(), tree);
    let empty = fresh_document::<OctoEngine>(&Tree::default(), client(2), config()).unwrap();
    assert_eq!(load(empty.as_bytes()).tree().unwrap(), Tree::default());
}
