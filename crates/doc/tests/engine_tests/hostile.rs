//! Bytes that nobody honest sends.
//!
//! A short, repeatable run over damaged real messages and well-formed nonsense. It has no way to
//! look for new paths by itself; a coverage-guided fuzzer would belong in a `fuzz/` directory of
//! its own.

use std::collections::BTreeMap;

use zettel_doc::engine::{
    Anchor, ApplyError, AwarenessUpdate, DocEngine, Edit, EditError, Message, MessageLimits,
    SnapshotError,
};

use crate::crafted::{damage, hex, nonsense};
use crate::documents::{block, empty, everything};
use crate::fixtures::Fixture;
use crate::peers::Random;

/// Updates that crash or hang other engines, from the reports y-crdt 720, 749, 806 and 807.
const KNOWN: [&str; 6] = [
    "01010000520000000000",
    "030301010701000000790001000301010000341401010005280111170302000103050101007e",
    "0401b3b30101810101010501b3b3010101010101010101010101010101010101010101005603010101010101290101013a0187010101010101010101010101010101090101010101012b010001010101010101010101",
    "010101000201017401013100",
    "010302b301240101010700010200010101010102b3018c012401170101010101010101010101010178010109010101320100010122010101010101000000360100b906",
    "01010100000100",
];

/// Does with the bytes everything the server would, and says how it ended.
fn feed(updates: &[Vec<u8>]) -> &'static str {
    let mut engine = empty(1_000);
    let mut outcome = "refused";
    for update in updates {
        let before = everything(&engine);
        match engine.apply_update(update) {
            Ok(_) => outcome = "accepted",
            Err(ApplyError::Refused(_)) => {
                // The order of the keys in an object is not fixed, so only the length compares.
                assert_eq!(everything(&engine).len(), before.len());
            }
            Err(ApplyError::Fault(_)) => {
                assert!(engine.tree().is_err(), "a faulty engine must not be used");
                return "fault";
            }
        }
    }
    // Whatever was accepted can be read, sent, stored or not stored, and edited.
    engine.tree().unwrap();
    engine.state_vector().unwrap();
    let outcome = match engine.encode_snapshot() {
        Ok(_) => outcome,
        Err(SnapshotError::UpdatesHeld(_)) => "held",
        Err(SnapshotError::Unloadable(_)) => "unloadable",
        Err(SnapshotError::Differs(_)) => "differs",
        Err(SnapshotError::Fault(fault)) => panic!("{fault}"),
    };
    let nodes = vec![block("new").into()];
    match engine.edit(&Edit::ReplaceAll { nodes }) {
        Ok(_) => assert!(engine.tree().unwrap().plain_text().starts_with("new")),
        Err(EditError::Fault(_)) => return "fault in an edit",
        Err(EditError::Refused(refusal)) => panic!("{refusal}"),
    }
    outcome
}

#[test]
fn updates_that_break_other_engines_do_no_harm() {
    for update in KNOWN {
        feed(&[hex(update)]);
    }
}

#[test]
fn damaged_and_senseless_updates_do_no_harm() {
    let corpus = Fixture::load("corpus").everything();
    let mut random = Random::new(1);
    let mut outcomes = BTreeMap::new();
    for _ in 0..12_000 {
        let updates = [0, 1].map(|_| {
            if random.chance(50) {
                nonsense(&mut random)
            } else {
                let (one, other) = (random.below(corpus.len()), random.below(corpus.len()));
                damage(&mut random, &corpus[one], &corpus[other])
            }
        });
        let outcome = feed(&updates);
        *outcomes.entry(outcome).or_insert(0) += 1;
    }
    // Otherwise the inputs are all turned away at the door and test nothing.
    assert!(outcomes["accepted"] > 1_000, "{outcomes:?}");
    // Some of the documents cannot be trusted to a snapshot, and that has to be noticed.
    assert!(outcomes["differs"] > 0, "{outcomes:?}");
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
