//! The known faults of y-octo 0.5.0, each one either impossible to run into or noticed.
//!
//! When a new version fixes one, its test here may fail, and what works around it can go.

use std::collections::BTreeMap;

use zettel_doc::engine::{
    Applied, ApplyError, AttrValue, ClientId, Config, DocEngine, Edit, EditError, EditRefusal,
    Element, Fault, Mark, MarkName, MarkValue, Node, NodePath, Number, OctoEngine, Refusal,
    SnapshotError, Stored, TextRun,
};

use crate::crafted::{
    Bytes, ELEMENT, HAS_LEFT, HAS_RIGHT, STRING, TEXT, TYPE, hex, marked, nonsense,
};
use crate::documents::{apply, block, client, config, elements, empty, insert, loaded, refusal};
use crate::fixtures::{Fixture, tree_json};
use crate::peers::{Letters, Peer, Random};

/// y-octo writes 2^31 in a mark as 2147483600 and wraps 2^64 - 1 to -1.
#[test]
fn a_number_that_would_change_in_a_mark_is_refused() {
    for number in [
        "2147483648",
        "4294967296",
        "-2147483649",
        "18446744073709551615",
        "0.1",
        "1e21",
        "-0",
        "1.0",
        r#"{"size":2147483648}"#,
        r#"{"sizes":[1,[2147483648]]}"#,
    ] {
        let mut engine = empty(9);
        let expected = Refusal::NumberInMark("size".to_owned());
        assert_eq!(refusal(&mut engine, &marked(number)), expected, "{number}");
        assert_eq!(engine.tree().unwrap().children, []);
    }
}

#[test]
fn every_other_value_in_a_mark_survives_storage() {
    for json in [
        "2147483647",
        "-2147483648",
        "0",
        "true",
        r#""2147483648""#,
        r#"{"size":-5,"text":"\u00fc \ud83d\udd25","list":[1,null,{"a":false}]}"#,
        "{}",
    ] {
        let mut engine = empty(9);
        assert!(matches!(
            apply(&mut engine, &marked(json)),
            Applied::Changed { .. }
        ));
        let snapshot = engine.encode_snapshot().unwrap();
        let copy = loaded(Some(snapshot.as_bytes()), &[]);
        let expected: serde_json::Value = serde_json::from_str(json).unwrap();
        let tree = tree_json(&copy.tree().unwrap());
        assert_eq!(tree[0]["c"][0]["t"][0][1]["size"], expected, "{json}");
    }
}

#[test]
fn the_server_cannot_put_such_a_number_in_a_mark_either() {
    let mut engine = empty(9);
    let size = AttrValue::Number(Number::new(2_147_483_648.0).unwrap());
    let run = TextRun::new("x");
    let run = run.with_mark(MarkName::plain("size"), [("size".to_owned(), size)].into());
    let nodes = vec![Element::new("textBlock").with_child(run).into()];
    let refused = engine.edit(&Edit::ReplaceAll { nodes }).unwrap_err();
    let expected = EditRefusal::NumberInMark("size".to_owned());
    assert_eq!(refused, EditError::Refused(expected));
}

/// With its feature `serde_json`, y-octo cuts integers to 32 bits on the way in.
#[test]
fn numbers_in_attributes_are_stored_as_a_browser_stores_them() {
    let fixture = Fixture::load("numbers");
    let numbers = fixture.texts("number");
    assert!(!numbers.is_empty());
    for (number, bytes) in numbers.into_iter().zip(fixture.all("encoded")) {
        let mut engine = empty(9);
        insert(&mut engine, 0, vec![block("x").into()]);
        let number = Number::new(number.parse().unwrap()).unwrap();
        let set = Edit::SetAttribute {
            element: [0].into(),
            name: "n".to_owned(),
            value: AttrValue::Number(number),
        };
        let update = engine.edit(&set).unwrap().unwrap();
        // The name, one value, and the value itself.
        let expected = Bytes::default().text("n").uint(1).raw(bytes).0;
        assert!(
            update
                .windows(expected.len())
                .any(|bytes| bytes == expected),
            "{number:?} in {update:02x?}"
        );

        let snapshot = engine.encode_snapshot().unwrap();
        let tree = loaded(Some(snapshot.as_bytes()), &[]).tree().unwrap();
        assert_eq!(
            elements(&tree)[0].attributes["n"],
            AttrValue::Number(number)
        );
    }
}

/// When one update deletes both text and the end of a mark, Yjs also removes a marker that is left
/// over. y-octo does not. What everybody sees is the same.
#[test]
fn a_left_over_marker_changes_nothing_that_shows() {
    let fixture = Fixture::load("cleanup");
    let mut engine = empty(9);
    for update in fixture.all("update") {
        assert_eq!(
            apply(&mut engine, update),
            Applied::Changed { cleanup: None }
        );
    }
    assert_eq!(tree_json(&engine.tree().unwrap()), fixture.tree());
    let _ = apply(&mut engine, fixture.one("tidied"));
    assert_eq!(tree_json(&engine.tree().unwrap()), fixture.tree());
    engine.encode_snapshot().unwrap();
}

/// The cleanup y-octo does make is reported, so that it can be stored and relayed. It takes two
/// editors that format and delete the same text, which happens by itself soon enough. Someone who
/// gets the updates in another order may tidy up more, but sees the same.
#[test]
fn a_cleanup_brings_others_to_the_same_document() {
    let mut cleanups = 0;
    for seed in 0..120 {
        let (mut random, mut letters) = (Random::new(seed), Letters::default());
        let mut peers = [Peer::new(1), Peer::new(2)];
        peers[0].edit(&mut random, &mut letters);
        let mut updates = peers[0].take();
        for update in &updates {
            peers[1].receive(update);
        }
        for _ in 0..6 {
            let peer = &mut peers[random.below(2)];
            peer.edit(&mut random, &mut letters);
            updates.extend(peer.take());
        }

        let (mut engine, mut log) = (empty(9), Vec::new());
        for update in updates {
            let applied = apply(&mut engine, &update);
            log.push(update);
            if let Applied::Changed { cleanup } = applied {
                cleanups += usize::from(cleanup.is_some());
                log.extend(cleanup);
            }
        }
        random.shuffle(&mut log);
        let mut other = empty(10);
        for update in &log {
            let _ = apply(&mut other, update);
        }
        assert_eq!(other.tree().unwrap(), engine.tree().unwrap());
        assert_eq!(
            other.state_vector().unwrap(),
            engine.state_vector().unwrap()
        );
    }
    assert!(cleanups > 0);
}

/// Updates that are accepted and leave a document that loads as another one, or not at all. The
/// last pair are the 49 bytes that were first found.
#[test]
fn a_document_that_does_not_survive_storage_has_no_snapshot() {
    let cases = [
        (
            vec!["0103010008010764656661756c740177017688010001770176c7010101010600"],
            Some(SnapshotError::Differs("content")),
        ),
        (
            vec!["0103010007010764656661756c74062400010002696406f09f94a5c3a98101010300"],
            Some(SnapshotError::Differs("set of deletions")),
        ),
        (
            vec![
                "01030304c10226031403a84d17017ec805060205017800",
                "0104030007010000070003030007000301060400030202017700",
            ],
            None,
        ),
    ];
    for (updates, expected) in cases {
        let mut engine = empty(9);
        let mut log = Vec::new();
        for update in updates {
            let update = hex(update);
            if engine.apply_update(&update).is_ok() {
                log.push(update);
            }
        }
        let error = engine.encode_snapshot().unwrap_err();
        assert!(expected.is_none_or(|expected| error == expected), "{error}");
        // The log still brings the document back.
        assert_eq!(loaded(None, &log).tree().unwrap(), engine.tree().unwrap());
    }
}

/// An update can wait for text that somebody else is about to write, and claim a place that turns
/// out not to exist. y-octo then fails on the innocent update.
#[test]
fn a_trap_for_somebody_elses_update_can_be_removed() {
    let mut victim = empty(5);
    let first = insert(&mut victim, 0, vec![block("ab").into()]);
    let second = insert(&mut victim, 1, vec![block("cd").into()]);

    // Something between the first block and the first letter in it, which are not neighbours.
    let trap = Bytes::default().uints([1, 1, 66, 0]);
    let trap = trap.item(HAS_LEFT | HAS_RIGHT | STRING).uints([5, 0, 5, 2]);
    let trap = trap.text("!").uint(0).0;

    let mut room = empty(1_000);
    assert_eq!(apply(&mut room, &trap), Applied::Held { cleanup: None });
    let fault = room.apply_update(&first).unwrap_err();
    assert!(matches!(fault, ApplyError::Fault(Fault::Failed(_))));
    assert_eq!(room.tree(), Err(Fault::Unusable));

    let mut log = vec![trap];
    let mut room = loaded(None, &log);
    assert!(room.apply_update(&first).is_err(), "a reload does not help");
    let room = loaded(None, &log);
    for entry in room.held_log_entries().into_iter().rev() {
        log.remove(entry);
    }
    let mut room = loaded(None, &log);
    for update in [first, second] {
        assert!(matches!(apply(&mut room, &update), Applied::Changed { .. }));
    }
    assert_eq!(room.tree().unwrap().plain_text(), "ab\ncd");
}

/// The nodes of an edit stay in memory once they are made, so a refused one must make none. That
/// cannot be seen from here, but that nothing else happened can.
#[test]
fn a_refused_edit_leaves_no_trace() {
    let mut engine = empty(9);
    insert(&mut engine, 0, vec![block("x").into()]);
    let before = (engine.tree().unwrap(), engine.state_vector().unwrap());
    let edit = Edit::Insert {
        parent: [0, 7].into(),
        index: 0,
        nodes: vec![block("y").into()],
    };
    for _ in 0..3 {
        let refused = engine.edit(&edit).unwrap_err();
        assert_eq!(refused, EditError::Refused(EditRefusal::NoSuchElement));
    }
    assert_eq!(
        (engine.tree().unwrap(), engine.state_vector().unwrap()),
        before
    );
}

/// A panic in y-octo makes the document panic again when it is dropped. In a debug build this
/// update runs into one.
#[test]
fn a_panic_stays_inside_the_engine() {
    let mut random = Random::new(1);
    let mut faults = BTreeMap::new();
    for _ in 0..3_000 {
        let mut engine = empty(9);
        let update = nonsense(&mut random);
        if engine.apply_update(&update).is_err() {
            continue;
        }
        if let Err(EditError::Fault(fault)) = engine.edit(&Edit::ReplaceAll { nodes: vec![] }) {
            assert_eq!(engine.tree(), Err(Fault::Unusable));
            *faults.entry(fault.to_string()).or_insert(0) += 1;
        }
    }
    if cfg!(debug_assertions) {
        assert!(
            faults.keys().any(|fault| fault.contains("panicked")),
            "{faults:?}"
        );
    }
}

/// Yjs replaces both halves of a character that is cut in two.
#[test]
fn a_mark_never_cuts_a_character_in_two() {
    use zettel_doc::engine::{Anchor, TextRange};

    let mut engine = OctoEngine::create(client(5), config()).unwrap();
    let update = insert(&mut engine, 0, vec![block("a🔥b").into()]);
    // The two halves of the character are at clocks 3 and 4.
    let behind = |clock| {
        let anchor = Bytes::default().uints([0, 5, clock]).raw(&[0x41]).0;
        Anchor::decode(&anchor).unwrap()
    };
    let range = TextRange {
        start: behind(2),
        end: behind(3),
    };
    let mark = Mark::plain("bold");
    engine.edit(&Edit::AddMark { range, mark }).unwrap();
    let tree = engine.tree().unwrap();
    assert_eq!(tree.plain_text(), "a🔥b");
    let [Node::Text(runs)] = elements(&tree)[0].children.as_slice() else {
        panic!("one text");
    };
    let bold = MarkName::plain("bold");
    let marks = runs.iter().map(|run| run.marks.contains_key(&bold));
    assert_eq!(marks.collect::<Vec<_>>(), [false, true, false]);
    assert_eq!(runs[1].marks[&bold], MarkValue::Attributes(BTreeMap::new()));
    drop(update);
}

/// What only a crafted update makes: content that is neither an element nor text.
#[test]
fn foreign_content_can_be_read_and_removed_but_not_edited() {
    // A string right inside the document, then a proper block with a text after it.
    let update = Bytes::default().uints([1, 4, 1, 0]);
    let update = update.item(STRING).in_root().text("abc");
    let update = update
        .item(HAS_LEFT | TYPE)
        .uints([1, 2, ELEMENT])
        .text("textBlock");
    let update = update.item(TYPE).in_item(1, 3).uint(TEXT);
    let update = update.item(STRING).in_item(1, 4).text("x").uint(0).0;

    let config = Config::new([]);
    let stored = Stored {
        snapshot: None,
        log: vec![&update],
    };
    let mut engine = OctoEngine::load(ClientId::random(), &stored, config).unwrap();
    let tree = engine.tree().unwrap();
    assert_eq!(tree.children[0], Node::Foreign);
    assert_eq!(tree.plain_text(), "x");
    let insert = Edit::Insert {
        parent: NodePath::ROOT,
        index: 1,
        nodes: vec![],
    };
    let refused = engine.edit(&insert).unwrap_err();
    assert_eq!(refused, EditError::Refused(EditRefusal::ForeignContent));
    engine
        .edit(&Edit::ReplaceAll {
            nodes: vec![block("y").into()],
        })
        .unwrap();
    assert_eq!(engine.tree().unwrap().plain_text(), "y");
    engine.encode_snapshot().unwrap();
}
