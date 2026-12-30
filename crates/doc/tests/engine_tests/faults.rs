//! The known faults of y-octo 0.5.0, each one either impossible to run into or noticed.
//!
//! When a new version fixes one, its test here may fail, and what works around it can go.

use std::collections::BTreeMap;

use zettel_doc::engine::{
    Applied, ApplyError, AttrValue, ClientId, Config, DocEngine, Edit, EditError, EditRefusal,
    Element, Fault, Mark, MarkName, MarkValue, Node, NodePath, Number, OctoEngine, Refusal,
    SnapshotError, Stored, TextRun,
};

use crate::crafted::{Bytes, ELEMENT, HAS_LEFT, STRING, TEXT, TYPE, hex, marked, nonsense};
use crate::documents::{
    apply, block, changed, client, config, elements, empty, insert, loaded, refusal,
};
use crate::fixtures::{Fixture, tree_json};
use crate::peers::{Letters, Peer, Random};
use crate::plain_text::PlainText as _;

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
    let refused = engine
        .edit(engine.revision(), &Edit::ReplaceAll { nodes })
        .unwrap_err();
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
        let update = engine.edit(engine.revision(), &set).unwrap().unwrap();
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
        assert_eq!(apply(&mut engine, update), changed());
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
            if let Applied::Changed { cleanup, .. } = applied {
                cleanups += usize::from(cleanup.is_some());
                log.extend(cleanup);
            }
        }
        // Another editor, and a page that is loaded again.
        let mut other = Peer::new(10);
        random.shuffle(&mut log[1..]);
        for update in &log {
            other.receive(update);
        }
        let other = loaded(Some(&other.everything()), &[]);
        assert_eq!(other.tree().unwrap(), engine.tree().unwrap());
        assert_eq!(other.state_vector(), engine.state_vector());
    }
    assert!(cleanups > 0);
}

/// Updates that leave a document which loads as another one. From a peer the engine refuses them,
/// but nobody knows what a database has.
#[test]
fn a_document_that_does_not_survive_storage_has_no_snapshot() {
    for (update, differs) in [
        (
            "0103010008010764656661756c740177017688010001770176c7010101010600",
            "content",
        ),
        (
            "0103010007010764656661756c74062400010002696406f09f94a5c3a98101010300",
            "set of deletions",
        ),
    ] {
        let update = hex(update);
        assert!(matches!(
            refusal(&mut empty(9), &update),
            Refusal::Unsupported(_)
        ));
        let engine = loaded(None, std::slice::from_ref(&update));
        let error = engine.encode_snapshot().unwrap_err();
        assert_eq!(error, SnapshotError::Differs(differs));
        // The log still brings the document back.
        let copy = loaded(None, &[update]);
        assert_eq!(copy.tree().unwrap(), engine.tree().unwrap());
    }
}

/// The 49 bytes that first showed a document which could not load itself.
#[test]
fn updates_that_would_spoil_every_snapshot_are_refused() {
    let mut engine = empty(9);
    for update in [
        "01030304c10226031403a84d17017ec805060205017800",
        "0104030007010000070003030007000301060400030202017700",
    ] {
        refusal(&mut engine, &hex(update));
    }
    assert_eq!(engine.encode_snapshot().unwrap().as_bytes(), [0, 0]);
}

/// Traps for client 5 and client 77: a letter that claims to stand next to the first one that
/// client 5 will type, and a deletion of something that client 77 has yet to write.
#[test]
fn a_trap_never_gets_into_the_document() {
    for trap in ["01014200c405000502012100", "00014d01e80701"] {
        let mut room = empty(1_000);
        assert_eq!(refusal(&mut room, &hex(trap)), Refusal::WouldWait);
        for (at, victim) in [(0, 5), (1, 77)] {
            let typed = insert(&mut empty(victim), 0, vec![block("ab").into()]);
            assert_eq!(apply(&mut room, &typed), changed());
            assert_eq!(room.tree().unwrap().children.len(), at + 1);
        }
        room.encode_snapshot().unwrap();
    }
}

/// Yjs believes whoever writes under an id, so what comes after it from the owner would be lost.
#[test]
fn nobody_writes_under_the_id_of_somebody_else() {
    let mut room = empty(1_000);
    let first = insert(&mut empty(5), 0, vec![block("ab").into()]);
    let refused = |room: &mut OctoEngine, update: &[u8], client_id| match room
        .apply_update(update, client(client_id))
    {
        Err(ApplyError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    };
    let other = Refusal::OtherClient { client: 5 };
    assert_eq!(refused(&mut room, &first, 6), other);
    assert!(room.apply_update(&first, client(5)).is_ok());

    // Not even what is known, what is empty, or what has nothing in it.
    assert_eq!(refused(&mut room, &first, 6), other);
    let collected = [1, 1, 5, 4, 0, 1, 0];
    let gap = [1, 1, 5, 4, 10, 1, 0];
    let nothing = [1, 0, 5, 4, 0];
    let hidden = [2, 1, 6, 0, 0, 1, 1, 5, 4, 0, 1, 0];
    for update in [&collected[..], &gap, &nothing, &hidden] {
        assert_eq!(refused(&mut room, update, 6), other, "{update:?}");
    }
    // Deleting what others wrote is allowed.
    let deletes = [0, 1, 5, 1, 2, 1];
    assert!(room.apply_update(&deletes, client(6)).is_ok());
    assert_eq!(room.tree().unwrap().plain_text(), "b");
    // A log has the updates of everybody.
    assert_eq!(loaded(None, &[first]).clients(), 1);
}

#[test]
fn a_negative_number_in_a_mark_is_a_number() {
    let mut engine = empty(9);
    let _ = apply(&mut engine, &marked(r#"{"size":-5}"#));
    let tree = engine.tree().unwrap();
    let [Node::Text(runs)] = elements(&tree)[0].children.as_slice() else {
        panic!("one text");
    };
    let expected = BTreeMap::from([("size".to_owned(), AttrValue::from(-5))]);
    let size = &runs[0].marks[&MarkName::plain("size")];
    assert_eq!(*size, MarkValue::Attributes(expected));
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
        let refused = engine.edit(engine.revision(), &edit).unwrap_err();
        assert_eq!(refused, EditError::Refused(EditRefusal::NoSuchElement));
    }
    assert_eq!(
        (engine.tree().unwrap(), engine.state_vector().unwrap()),
        before
    );
}

/// A panic in y-octo makes the document panic again when it is dropped. In a debug build, some
/// crafted updates run into one when something is deleted after them. A peer gets none of these
/// past the engine, but they could be in a database.
#[test]
fn a_panic_stays_inside_the_engine() {
    let mut random = Random::new(1);
    let mut panics = 0;
    for _ in 0..3_000 {
        let updates = nonsense(&mut random);
        let stored = Stored {
            snapshot: None,
            log: updates.iter().map(Vec::as_slice).collect(),
        };
        let Ok(mut engine) = OctoEngine::load(client(9), &stored, Config::new([])) else {
            continue;
        };
        let edit = Edit::ReplaceAll { nodes: vec![] };
        let edited = engine.edit(engine.revision(), &edit);
        if let Err(EditError::Fault(fault)) = edited {
            panics += usize::from(matches!(fault, Fault::Panicked(_)));
            assert_eq!(engine.tree(), Err(Fault::Unusable));
        }
    }
    if cfg!(debug_assertions) {
        assert!(panics > 0);
    }
}

/// Yjs replaces both halves of a character that is cut in two.
#[test]
fn a_mark_never_cuts_a_character_in_two() {
    use zettel_doc::engine::{Anchor, RangeLimit, TextRange};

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
    let most = RangeLimit {
        units: 4,
        texts: 1,
        overlap: 1,
    };
    engine
        .edit(
            engine.revision(),
            &Edit::AddMark {
                range,
                mark,
                most,
                beside: zettel_doc::engine::Beside::Every,
            },
        )
        .unwrap();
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
    let refused = engine.edit(engine.revision(), &insert).unwrap_err();
    assert_eq!(refused, EditError::Refused(EditRefusal::ForeignContent));
    engine
        .edit(
            engine.revision(),
            &Edit::ReplaceAll {
                nodes: vec![block("y").into()],
            },
        )
        .unwrap();
    assert_eq!(engine.tree().unwrap().plain_text(), "y");
    engine.encode_snapshot().unwrap();
}
