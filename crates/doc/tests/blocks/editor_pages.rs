//! Pages as the editor in the browser writes them. Its own tests keep these files, each with the bytes of
//! a document and the blocks that have to be read from it.

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use serde_json::Value;
use zettel_api::{Block, ThreadId};
use zettel_doc::blocks::{comment_mark, read, replace};
use zettel_doc::engine::{
    ClientId, DocEngine as _, MarkValue, Node, OctoEngine, Stored, TextRun, Tree,
};
use zettel_doc::schema::engine_config;

const PAGES: [(&str, &str); 3] = [
    (
        "every block",
        include_str!("../../../../web/src/editor/contract/editor-every-block.json"),
    ),
    (
        "inline",
        include_str!("../../../../web/src/editor/contract/editor-inline.json"),
    ),
    (
        "edited by two people",
        include_str!("../../../../web/src/editor/contract/editor-edited.json"),
    ),
];

/// The document of a page, as the editor has written it.
fn written(page: &Value) -> Tree {
    let update = BASE64_STANDARD
        .decode(page["update"].as_str().unwrap())
        .unwrap();
    let stored = Stored {
        snapshot: Some(&update),
        log: Vec::new(),
    };
    let document = OctoEngine::load(ClientId::random(), &stored, engine_config()).unwrap();
    document.tree().unwrap()
}

#[test]
fn what_the_editor_writes_is_read_as_it_was_meant() {
    for (name, page) in PAGES {
        let page: Value = serde_json::from_str(page).unwrap();
        let expected: Vec<Block> = serde_json::from_value(page["blocks"].clone()).unwrap();
        let tree = written(&page);
        assert_eq!(read(&tree), expected, "{name}");
        // And written back, it changes nothing.
        assert_eq!(replace(&tree, &expected).unwrap(), [], "{name}");
    }
}

fn runs(nodes: &[Node]) -> Vec<&TextRun> {
    let runs = nodes.iter().map(|node| match node {
        Node::Element(element) => runs(&element.children),
        Node::Text(runs) => runs.iter().collect(),
        Node::Foreign => Vec::new(),
    });
    runs.flatten().collect()
}

/// The server puts the mark of a thread on words, and takes it off by its name. Both have to be what the
/// binding of the editor writes for the same thread, or a browser would have two marks for one comment.
#[test]
fn the_mark_of_a_thread_is_the_one_that_the_editor_writes() {
    let mut threads = 0;
    for (name, page) in PAGES {
        let page: Value = serde_json::from_str(page).unwrap();
        let tree = written(&page);
        let marks = runs(&tree.children).into_iter().flat_map(|run| &run.marks);
        for (stored, value) in marks.filter(|(stored, _)| stored.mark_type() == "comment") {
            let MarkValue::Attributes(attributes) = value else {
                panic!("{name}: {value:?}");
            };
            let thread = attributes["threadId"].as_text().unwrap();
            let ours = comment_mark(ThreadId(uuid::Uuid::parse_str(thread).unwrap()));
            assert_eq!(
                (&ours.name, &ours.attributes),
                (stored, attributes),
                "{name}"
            );
            threads += 1;
        }
    }
    assert!(threads >= 3, "{threads}");
}
