//! What real Yjs and y-tiptap wrote. `../engine_fixtures/generate.mjs` records it.

use std::fs;

use serde_json::{Value as Json, json};
use zettel_doc::engine::{MarkValue, Node, Tree};

use crate::crafted::Bytes;

pub(crate) const DIRECTORY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/engine_fixtures");

/// The records of one file, in order.
pub(crate) struct Fixture(Vec<(String, Vec<u8>)>);

impl Fixture {
    pub(crate) fn load(name: &str) -> Self {
        let bytes = fs::read(format!("{DIRECTORY}/{name}.bin")).unwrap();
        let mut rest = bytes.as_slice();
        let mut records = Vec::new();
        while !rest.is_empty() {
            let name = String::from_utf8(piece(&mut rest)).unwrap();
            records.push((name, piece(&mut rest)));
        }
        Self(records)
    }

    /// Every record with this name.
    pub(crate) fn all(&self, name: &str) -> Vec<&[u8]> {
        let named = self.0.iter().filter(|(found, _)| found == name);
        named.map(|(_, bytes)| bytes.as_slice()).collect()
    }

    pub(crate) fn one(&self, name: &str) -> &[u8] {
        let found = self.all(name);
        assert_eq!(found.len(), 1, "one record called {name}");
        found[0]
    }

    pub(crate) fn texts(&self, name: &str) -> Vec<&str> {
        let texts = self.all(name).into_iter();
        texts.map(|bytes| str::from_utf8(bytes).unwrap()).collect()
    }

    pub(crate) fn tree(&self) -> Json {
        serde_json::from_slice(self.one("tree")).unwrap()
    }

    pub(crate) fn records(self) -> Vec<(String, Vec<u8>)> {
        self.0
    }

    pub(crate) fn everything(self) -> Vec<Vec<u8>> {
        self.0.into_iter().map(|(_, bytes)| bytes).collect()
    }
}

/// Writes a file for [`Fixture::load`].
pub(crate) fn write(name: &str, records: &[(&str, Vec<u8>)]) {
    let bytes = records
        .iter()
        .fold(Bytes::default(), |bytes, (name, data)| {
            bytes.text(name).uint(data.len() as u64).raw(data)
        });
    fs::write(format!("{DIRECTORY}/{name}.bin"), bytes.0).unwrap();
}

/// Bytes with their length in front.
fn piece(rest: &mut &[u8]) -> Vec<u8> {
    let mut len = 0;
    let mut shift = 0;
    loop {
        let (byte, after) = rest.split_first().unwrap();
        *rest = after;
        len |= usize::from(byte & 0x7f) << shift;
        shift += 7;
        if *byte < 0x80 {
            break;
        }
    }
    let (piece, after) = rest.split_at(len);
    *rest = after;
    piece.to_vec()
}

/// A tree in the form of the fixtures.
pub(crate) fn tree_json(tree: &Tree) -> Json {
    nodes_json(&tree.children)
}

fn nodes_json(nodes: &[Node]) -> Json {
    nodes.iter().map(node_json).collect()
}

fn node_json(node: &Node) -> Json {
    match node {
        Node::Element(element) => {
            let attributes = element.attributes.iter();
            let attributes: Json = attributes.map(|(k, v)| (k.clone(), v.to_json())).collect();
            json!({ "n": element.name, "a": attributes, "c": nodes_json(&element.children) })
        }
        Node::Text(runs) => {
            let run = |run: &zettel_doc::engine::TextRun| {
                let marks = run.marks.iter();
                let marks = marks.map(|(name, value)| (name.as_str().to_owned(), mark_json(value)));
                json!([run.text, marks.collect::<Json>()])
            };
            json!({ "t": runs.iter().map(run).collect::<Json>() })
        }
        Node::Foreign => json!("foreign"),
    }
}

fn mark_json(value: &MarkValue) -> Json {
    match value {
        MarkValue::Attributes(attributes) => {
            let attributes = attributes.iter();
            attributes.map(|(k, v)| (k.clone(), v.to_json())).collect()
        }
        MarkValue::Opaque(value) => value.to_json(),
    }
}
