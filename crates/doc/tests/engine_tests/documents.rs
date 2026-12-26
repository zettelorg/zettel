//! Short ways to make and compare documents.

use zettel_doc::engine::{
    Applied, ApplyError, ClientId, Config, DocEngine, Edit, Element, Node, NodePath, OctoEngine,
    Stored, TextRun, Tree,
};

pub(crate) fn config() -> Config {
    Config::new(["textBlock", "codeBlock", "tableCell", "tableHeader"])
}

pub(crate) fn client(id: u64) -> ClientId {
    ClientId::new(id).unwrap()
}

pub(crate) fn empty(id: u64) -> OctoEngine {
    OctoEngine::create(client(id), config()).unwrap()
}

pub(crate) fn loaded(snapshot: Option<&[u8]>, log: &[Vec<u8>]) -> OctoEngine {
    let log = log.iter().map(Vec::as_slice).collect();
    OctoEngine::load(ClientId::random(), &Stored { snapshot, log }, config()).unwrap()
}

/// Applies what must be accepted, and the cleanup that comes with it goes to `others`.
pub(crate) fn apply(engine: &mut OctoEngine, update: &[u8]) -> Applied {
    engine.apply_update(update).unwrap()
}

pub(crate) fn refusal(engine: &mut OctoEngine, update: &[u8]) -> zettel_doc::engine::Refusal {
    match engine.apply_update(update) {
        Err(ApplyError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

/// Everything in the document, held updates too.
pub(crate) fn everything(engine: &OctoEngine) -> Vec<u8> {
    engine.diff(&[0]).unwrap()
}

pub(crate) fn block(text: &str) -> Element {
    Element::new("textBlock").with_child(TextRun::new(text))
}

pub(crate) fn insert(engine: &mut OctoEngine, index: usize, nodes: Vec<Node>) -> Vec<u8> {
    let parent = NodePath::ROOT;
    let edit = Edit::Insert {
        parent,
        index,
        nodes,
    };
    engine.edit(&edit).unwrap().unwrap()
}

pub(crate) fn elements(tree: &Tree) -> Vec<&Element> {
    let children = tree.children.iter();
    children
        .map(|node| match node {
            Node::Element(element) => element,
            Node::Text(_) | Node::Foreign => panic!("an element"),
        })
        .collect()
}
