//! Bytes that nobody honest sends.
//!
//! A short, repeatable run over damaged real messages and well-formed nonsense. It has no way to
//! look for new paths by itself; a coverage-guided fuzzer would belong in a `fuzz/` directory of
//! its own.

use std::collections::BTreeMap;

use zettel_doc::engine::{
    Anchor, ApplyError, AwarenessUpdate, DocEngine, Edit, EditError, Fault, Message, MessageLimits,
    OctoEngine, SnapshotError, Stored,
};

use crate::crafted::{damage, hex, more_nonsense, nonsense};
use crate::documents::{block, client, config, empty, loaded, writer};
use crate::fixtures::Fixture;
use crate::peers::Random;
use crate::plain_text::PlainText as _;

const ROUNDS: usize = 6_000;

/// Updates that crash or hang other engines, from the reports y-crdt 720, 749, 806 and 807.
const KNOWN: [&str; 6] = [
    "01010000520000000000",
    "030301010701000000790001000301010000341401010005280111170302000103050101007e",
    "0401b3b30101810101010501b3b3010101010101010101010101010101010101010101005603010101010101290101013a0187010101010101010101010101010101090101010101012b010001010101010101010101",
    "010101000201017401013100",
    "010302b301240101010700010200010101010102b3018c012401170101010101010101010101010178010109010101320100010122010101010101000000360100b906",
    "01010100000100",
];

/// Does with updates everything the server would, and says how it ended.
fn feed(engine: OctoEngine, updates: &[Vec<u8>]) -> &'static str {
    let (engine, outcome) = take_in(engine, updates);
    engine.map_or("fault", |engine| use_it(engine).unwrap_or(outcome))
}

/// Applies updates of peers. After a fault there is no engine any more.
fn take_in(mut engine: OctoEngine, updates: &[Vec<u8>]) -> (Option<OctoEngine>, &'static str) {
    let mut outcome = "refused";
    for update in updates {
        let before = (engine.state_vector(), engine.tree());
        match engine.apply_update(update, writer(update)) {
            Ok(_) => outcome = "accepted",
            Err(ApplyError::Refused(_)) => {
                assert_eq!((engine.state_vector(), engine.tree()), before);
            }
            Err(ApplyError::Fault(_)) => {
                assert!(engine.tree().is_err(), "a faulty engine must not be used");
                return (None, "fault");
            }
        }
    }
    (Some(engine), outcome)
}

/// Whatever was accepted can be read, sent, stored or not stored, and edited.
fn use_it(mut engine: OctoEngine) -> Option<&'static str> {
    engine.tree().unwrap();
    engine.state_vector().unwrap();
    let outcome = match engine.encode_snapshot() {
        Ok(_) => None,
        Err(SnapshotError::Unloadable(_)) => Some("unloadable"),
        Err(SnapshotError::Differs(_)) => Some("differs"),
        // In a debug build y-octo checks more, and panics.
        Err(SnapshotError::Fault(Fault::Panicked(_))) => return Some("panic"),
        Err(SnapshotError::Fault(fault)) => panic!("{fault}"),
    };
    let nodes = vec![block("new").into()];
    match engine.edit(engine.revision(), &Edit::ReplaceAll { nodes }) {
        Ok(_) => assert!(engine.tree().unwrap().plain_text().starts_with("new")),
        Err(EditError::Fault(_)) => return Some("panic"),
        Err(EditError::Refused(refusal)) => panic!("{refusal}"),
    }
    outcome
}

#[test]
fn updates_that_break_other_engines_do_no_harm() {
    for update in KNOWN {
        feed(empty(1_000), &[hex(update)]);
    }
}

#[test]
fn damaged_and_senseless_updates_do_no_harm() {
    let corpus = Fixture::load("corpus").everything();
    let mut random = Random::new(1);
    let mut outcomes = BTreeMap::new();
    for _ in 0..2 * ROUNDS {
        let mut updates = nonsense(&mut random);
        if random.chance(30) {
            let (one, other) = (random.below(corpus.len()), random.below(corpus.len()));
            updates.push(damage(&mut random, &corpus[one], &corpus[other]));
        }
        if random.chance(20) {
            let at = random.below(updates.len());
            updates[at] = damage(&mut random, &updates[at].clone(), &corpus[0]);
        }
        *outcomes.entry(feed(empty(1_000), &updates)).or_insert(0) += 1;
    }
    // Otherwise the inputs are all turned away at the door and test nothing.
    assert!(outcomes["accepted"] > 1_000, "{outcomes:?}");
    // What was accepted never strikes somebody who comes later.
    assert_eq!(outcomes.get("panic"), None, "{outcomes:?}");
}

/// The same on a page that was loaded, of which the engine does not know everything.
#[test]
fn senseless_updates_do_no_harm_to_a_page_that_was_loaded() {
    let mut random = Random::new(4);
    let mut outcomes = BTreeMap::new();
    for _ in 0..ROUNDS {
        let mut made = Vec::new();
        let first = more_nonsense(&mut random, 1, &mut made);
        let Some(engine) = take_in(empty(1_000), &first).0 else {
            continue;
        };
        let Ok(snapshot) = engine.encode_snapshot() else {
            continue;
        };
        let page = loaded(Some(snapshot.as_bytes()), &[]);
        let updates = more_nonsense(&mut random, 4, &mut made);
        *outcomes.entry(feed(page, &updates)).or_insert(0) += 1;
    }
    assert!(outcomes["accepted"] > 200, "{outcomes:?}");
    // Next to what was deleted before a page was loaded nobody checks what comes, because that
    // would take long. In a debug build y-octo may panic later on. A release build does not check
    // that, and goes on.
    if !cfg!(debug_assertions) {
        assert_eq!(outcomes.get("panic"), None, "{outcomes:?}");
    }
}

/// What is stored is not looked at as closely as what a peer sends, and may be damaged as well.
#[test]
fn damaged_storage_does_no_harm() {
    let corpus = Fixture::load("corpus");
    let pages = corpus.all("full");
    let mut random = Random::new(3);
    let mut loaded = 0;
    for round in 0..6_000 {
        let page = pages[round % pages.len()];
        let damaged = damage(&mut random, page, pages[0]);
        let made_up = nonsense(&mut random);
        let stored = Stored {
            snapshot: Some(if random.chance(50) { page } else { &damaged }),
            log: made_up.iter().map(Vec::as_slice).collect(),
        };
        if let Ok(engine) = OctoEngine::load(client(1_000), &stored, config()) {
            loaded += 1;
            use_it(engine);
        }
    }
    assert!(loaded > 100, "{loaded}");
}

#[test]
fn damaged_messages_do_no_harm() {
    let corpus = Fixture::load("corpus").everything();
    let engine = empty(1_000);
    let mut random = Random::new(2);
    for round in 0..40_000 {
        let source = &corpus[round % corpus.len()];
        let other = &corpus[random.below(corpus.len())];
        let bytes = damage(&mut random, source, other);
        let _ = Message::decode(&bytes, &MessageLimits::default());
        let _ = AwarenessUpdate::decode(&bytes);
        let _ = Anchor::decode(&bytes);
        let _ = engine.diff(&bytes);
    }
}
