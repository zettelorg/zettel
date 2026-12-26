//! What the server changes itself.

use zettel_doc::engine::{
    AttrValue, DocEngine, Edit, EditError, EditRefusal, Element, Node, NodePath, OctoEngine,
    TextRun,
};

use crate::crafted::{Bytes, too_early};
use crate::documents::{
    apply, block, changed, elements, empty, insert, is_unchanged, loaded, refusal,
};
use crate::fixtures::{Fixture, tree_json};
use crate::plain_text::PlainText as _;

fn replace(parent: impl Into<NodePath>, range: std::ops::Range<usize>, nodes: Vec<Node>) -> Edit {
    let parent = parent.into();
    Edit::Replace {
        parent,
        range,
        nodes,
    }
}

fn set(element: impl Into<NodePath>, name: &str, value: impl Into<AttrValue>) -> Edit {
    Edit::SetAttribute {
        element: element.into(),
        name: name.to_owned(),
        value: value.into(),
    }
}

fn refused(engine: &mut OctoEngine, edit: &Edit) -> EditRefusal {
    match engine.edit(engine.revision(), edit) {
        Err(EditError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

/// Makes the edits on the server and on a peer that only gets the updates.
fn edited(edits: &[Edit]) -> OctoEngine {
    let (mut server, mut peer) = (empty(1), empty(2));
    for edit in edits {
        if let Some(update) = server.edit(server.revision(), edit).unwrap() {
            assert_eq!(apply(&mut peer, &update), changed());
        }
    }
    assert_eq!(peer.tree().unwrap(), server.tree().unwrap());
    server
}

fn blocks(texts: &[&str]) -> Vec<Node> {
    texts.iter().map(|text| block(text).into()).collect()
}

#[test]
fn elements_are_inserted_replaced_and_deleted() {
    let insert = |index, texts| Edit::Insert {
        parent: NodePath::ROOT,
        index,
        nodes: blocks(texts),
    };
    let engine = edited(&[
        insert(0, &["a", "d"]),
        insert(1, &["b", "c"]),
        insert(4, &["e"]),
        replace(NodePath::ROOT, 1..3, blocks(&["B"])),
        replace(NodePath::ROOT, 0..1, vec![]),
    ]);
    assert_eq!(engine.tree().unwrap().plain_text(), "B\nd\ne");

    let engine = edited(&[
        insert(0, &["a", "b"]),
        Edit::ReplaceAll {
            nodes: blocks(&["c"]),
        },
    ]);
    assert_eq!(engine.tree().unwrap().plain_text(), "c");
}

#[test]
fn a_document_written_like_the_browser_reads_the_same() {
    for name in ["every-node", "session-3"] {
        let fixture = Fixture::load(name);
        let mut browser = empty(1);
        for update in fixture.all("update") {
            let _ = apply(&mut browser, update);
        }
        let nodes = browser.tree().unwrap().children;
        let copy = edited(&[Edit::ReplaceAll { nodes }]);
        assert_eq!(tree_json(&copy.tree().unwrap()), fixture.tree());
    }
}

#[test]
fn an_attribute_is_set_and_removed_once() {
    let mut engine = edited(&[
        Edit::ReplaceAll {
            nodes: blocks(&["a"]),
        },
        set([0], "indent", 3),
        set([0], "checked", true),
        set([0], "kind", "todo"),
    ]);
    let tree = engine.tree().unwrap();
    let expected = Element::new("textBlock")
        .with_attribute("indent", 3)
        .with_attribute("checked", true)
        .with_attribute("kind", "todo");
    assert_eq!(elements(&tree)[0].attributes, expected.attributes);

    assert_eq!(
        engine.edit(engine.revision(), &set([0], "indent", 3)),
        Ok(None)
    );
    assert!(
        engine
            .edit(engine.revision(), &set([0], "indent", AttrValue::Null))
            .unwrap()
            .is_some()
    );
    assert_eq!(
        engine.edit(engine.revision(), &set([0], "indent", AttrValue::Null)),
        Ok(None)
    );
    let tree = engine.tree().unwrap();
    assert!(!elements(&tree)[0].attributes.contains_key("indent"));
}

#[test]
fn what_does_not_exist_cannot_be_edited() {
    let mut engine = edited(&[Edit::ReplaceAll {
        nodes: blocks(&["a", "b"]),
    }]);
    let len = 2;
    for edit in [
        replace(NodePath::ROOT, 0..3, vec![]),
        replace(NodePath::ROOT, 3..3, blocks(&["c"])),
        replace(NodePath::ROOT, std::ops::Range { start: 2, end: 1 }, vec![]),
    ] {
        assert_eq!(
            refused(&mut engine, &edit),
            EditRefusal::IndexOutOfRange { len }
        );
    }
    for edit in [
        replace([2], 0..0, vec![]),
        // A text is not an element.
        replace([0, 0], 0..0, vec![]),
        set([0, 0], "a", "b"),
        set(NodePath::ROOT, "a", "b"),
    ] {
        assert_eq!(refused(&mut engine, &edit), EditRefusal::NoSuchElement);
    }
    let nameless = replace(NodePath::ROOT, 0..0, vec![Element::new("").into()]);
    assert_eq!(refused(&mut engine, &nameless), EditRefusal::EmptyName);
    let foreign = replace(NodePath::ROOT, 0..0, vec![Node::Foreign]);
    assert_eq!(refused(&mut engine, &foreign), EditRefusal::ForeignContent);
}

#[test]
fn an_edit_of_nothing_is_no_update() {
    let mut engine = empty(1);
    assert_eq!(
        engine.edit(engine.revision(), &Edit::ReplaceAll { nodes: vec![] }),
        Ok(None)
    );
    assert_eq!(
        engine.edit(engine.revision(), &replace(NodePath::ROOT, 0..0, vec![])),
        Ok(None)
    );
}

fn text_nodes(element: &Element) -> usize {
    let children = element.children.iter();
    children
        .filter(|child| matches!(child, Node::Text(_)))
        .count()
}

#[test]
fn elements_that_must_hold_a_text_never_go_without() {
    let mention = || Element::new("mention").with_attribute("id", "m");
    let row = Element::new("tableRow").with_child(Element::new("tableCell"));
    let mut engine = edited(&[
        Edit::ReplaceAll {
            nodes: vec![
                Element::new("textBlock").into(),
                Element::new("textBlock").with_child(mention()).into(),
                Element::new("table").with_child(row).into(),
                Element::new("divider").into(),
            ],
        },
        // Deletes the only text there is.
        replace([0], 0..1, vec![]),
        replace([0], 0..1, vec![mention().into()]),
    ]);
    let tree = engine.tree().unwrap();
    let [first, second, table, divider] = elements(&tree)[..] else {
        panic!("four blocks");
    };
    assert_eq!((text_nodes(first), text_nodes(second)), (1, 1));
    assert_eq!((text_nodes(table), text_nodes(divider)), (0, 0));
    let Node::Element(row) = &table.children[0] else {
        panic!("a row");
    };
    let Node::Element(cell) = &row.children[0] else {
        panic!("a cell");
    };
    assert_eq!(cell.children, [Node::Text(vec![])]);

    // A block that a browser left without a text gets one with the next edit.
    let bare = Bytes::default().uints([1, 1, 77, 0]).item(7).in_root();
    let bare = bare.uint(3).text("textBlock").uint(0).0;
    let _ = apply(&mut engine, &bare);
    let position = |engine: &OctoEngine| {
        let tree = engine.tree().unwrap();
        let mut blocks = elements(&tree).into_iter();
        blocks.position(|block| block.name == "textBlock" && text_nodes(block) == 0)
    };
    let index = position(&engine).unwrap();
    engine
        .edit(engine.revision(), &replace([index], 0..0, vec![]))
        .unwrap();
    assert_eq!(position(&engine), None);
}

/// Two editors that start typing in a block without a text make one each. They are one node of the
/// tree, and indexes count them as one.
#[test]
fn several_texts_in_a_row_are_edited_as_one() {
    let fixture = Fixture::load("two-texts");
    let load = || loaded(None, &[fixture.one("update").to_vec()]);
    let mention: Node = Element::new("mention").into();

    let mut engine = load();
    engine
        .edit(
            engine.revision(),
            &replace([0], 1..1, vec![mention.clone()]),
        )
        .unwrap();
    let tree = engine.tree().unwrap();
    assert_eq!(elements(&tree)[0].children.len(), 2);
    assert_eq!(elements(&tree)[0].children[1], mention);

    let mut engine = load();
    let new = Node::from(TextRun::new("new"));
    engine
        .edit(engine.revision(), &replace([0], 0..1, vec![new.clone()]))
        .unwrap();
    assert_eq!(elements(&engine.tree().unwrap())[0].children, [new]);
}

#[test]
fn a_peer_that_edits_at_the_same_time_keeps_its_text() {
    let (mut server, mut peer) = (empty(1), empty(2));
    let start = insert(&mut server, 0, blocks(&["one", "two"]));
    let _ = apply(&mut peer, &start);
    let theirs = insert(&mut peer, 2, blocks(&["three"]));
    let ours = server.edit(
        server.revision(),
        &Edit::ReplaceAll {
            nodes: blocks(&["new"]),
        },
    );
    let _ = apply(&mut server, &theirs);
    let _ = apply(&mut peer, &ours.unwrap().unwrap());
    assert_eq!(server.tree().unwrap(), peer.tree().unwrap());
    let text = server.tree().unwrap().plain_text();
    assert!(text.contains("new") && text.contains("three"), "{text}");
}

/// Somebody else adds a block in front, or types, after the tree was read. The path in the edit now
/// leads to another block, whose text would be gone.
#[test]
fn an_edit_planned_from_an_old_tree_is_refused() {
    let mut server = empty(1);
    insert(&mut server, 0, blocks(&["one", "two"]));
    let tree = server.tree().unwrap();
    let delete_second = replace(NodePath::ROOT, 1..2, vec![]);
    let theirs = insert(&mut empty(2), 0, blocks(&["just typed"]));
    let _ = apply(&mut server, &theirs);

    let everything = Edit::ReplaceAll { nodes: vec![] };
    for edit in [delete_second.clone(), everything, set([1], "indent", 1)] {
        let refused = server.edit(tree.revision(), &edit).unwrap_err();
        assert_eq!(refused, EditError::Refused(EditRefusal::Outdated));
    }
    // With a new look at the document it is possible, once.
    let tree = server.tree().unwrap();
    assert!(
        server
            .edit(tree.revision(), &delete_second)
            .unwrap()
            .is_some()
    );
    let refused = server.edit(tree.revision(), &delete_second).unwrap_err();
    assert_eq!(refused, EditError::Refused(EditRefusal::Outdated));

    // What changes nothing makes no tree old, and neither does an update that is refused.
    let tree = server.tree().unwrap();
    assert!(is_unchanged(&apply(&mut server, &theirs)));
    refusal(&mut server, &too_early(9));
    assert_eq!(server.revision(), tree.revision());
    // A copy of the document is another document.
    let copy = loaded(Some(&server.diff(&[0]).unwrap()), &[]);
    assert_ne!(copy.revision(), server.revision());
}
