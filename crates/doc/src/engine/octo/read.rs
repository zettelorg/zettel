//! Reads the content of a document.

use y_octo::{
    Doc, Id, JwstCodecError, JwstCodecResult, TextInsert, Transaction, Value, XMLElement,
    XMLFragment, XMLText,
};

use super::contained;
use super::convert::{append_delta, attribute_from_value};
use crate::engine::error::Fault;
use crate::engine::nodes::{self, NodeKind, Nodes, Parent};
use crate::engine::tree::{Element, Node};
use crate::engine::update::{self, utf16_len};

/// More levels than any document in an engine has. Reading stops there, so that not even a mistake
/// in counting them can use up the stack.
pub(super) const TOO_DEEP: usize = 512;

pub(super) fn children(doc: &Doc, root: &XMLFragment) -> JwstCodecResult<Vec<Node>> {
    doc.transact(|tx| nodes(tx, tx.xml_fragment(root)?.iter(), TOO_DEEP))?
}

/// Neighbouring texts become one node. When two people start typing in an empty block at the same
/// time, each of them may add a text, and it reads as one all the same.
fn nodes(
    tx: &Transaction<'_>,
    values: impl Iterator<Item = Value>,
    levels: usize,
) -> JwstCodecResult<Vec<Node>> {
    let too_deep = || JwstCodecError::IncompleteDocument("it nests too deeply to be read".into());
    let levels = levels.checked_sub(1).ok_or_else(too_deep)?;
    let mut nodes = Vec::new();
    for value in values {
        match value {
            Value::XMLElement(element) => {
                let element = tx.xml_element(&element)?;
                let attribute = |(name, value)| (name, attribute_from_value(&value));
                nodes.push(Node::Element(Element {
                    name: element.tag_name().to_string(),
                    attributes: element.attributes().into_iter().map(attribute).collect(),
                    children: self::nodes(tx, element.iter(), levels)?,
                }));
            }
            Value::XMLText(text) => {
                let delta = tx.xml_text(&text)?.to_delta();
                if let Some(Node::Text(runs)) = nodes.last_mut() {
                    append_delta(runs, delta);
                } else {
                    let mut runs = Vec::new();
                    append_delta(&mut runs, delta);
                    nodes.push(Node::Text(runs));
                }
            }
            Value::Any(_)
            | Value::Doc(_)
            | Value::Array(_)
            | Value::Map(_)
            | Value::Text(_)
            | Value::XMLFragment(_)
            | Value::XMLHook(_) => nodes.push(Node::Foreign),
        }
    }
    Ok(nodes)
}

/// Every element and text of a document. It stops at an element that is more than `max` deep, so a
/// document of any depth is safe to ask about.
pub(super) fn all_nodes(root: &XMLFragment, max: usize) -> Result<Nodes, Fault> {
    let mut nodes = Nodes::default();
    if contained(|| add_nodes(&mut nodes, root.iter(), Parent::Document, max))? {
        Ok(nodes)
    } else {
        Err(Fault::NestedTooDeeply { max })
    }
}

/// Returns whether it could go all the way down.
fn add_nodes(
    nodes: &mut Nodes,
    values: impl Iterator<Item = Value>,
    parent: Parent,
    levels: usize,
) -> bool {
    let mut add = |id: Option<Id>, kind| {
        let id = id.map(own_id)?;
        let len = 1;
        nodes.add(id, nodes::Node { kind, parent, len });
        Some(id)
    };
    let mut below = Vec::new();
    for value in values {
        if let Some(text) = value.to_xml_text() {
            add(text.id(), NodeKind::Text);
        }
        if let Some(element) = value.to_xml_element()
            && let Some(id) = add(element.id(), NodeKind::Element)
        {
            below.push((element, id));
        }
    }
    let Some(deeper) = levels.checked_sub(1) else {
        return below.is_empty();
    };
    let mut below = below.into_iter();
    below.all(|(element, id)| add_nodes(nodes, element.iter(), Parent::Item(id), deeper))
}

/// The id of an element or a text.
pub(super) fn id_of(node: &Value) -> Option<update::Id> {
    let element = node.to_xml_element().and_then(|element| element.id());
    element.or_else(|| node.to_xml_text()?.id()).map(own_id)
}

pub(super) fn own_id(id: Id) -> update::Id {
    update::Id {
        client: id.client,
        clock: id.clock,
    }
}

/// Which element or text is where, and which character of a text, by their ids. Two documents can
/// show the same and still differ in this: then an edit that lands well in one goes astray in the
/// other.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Layout(Vec<(usize, Placed)>);

#[derive(Debug, PartialEq)]
enum Placed {
    Element(Option<Id>),
    /// The characters are unknown if there is something in between that is none.
    Text(Option<Id>, Option<Vec<Stretch>>),
    Foreign,
}

/// Characters that one client wrote one after the other.
#[derive(Debug, PartialEq)]
pub(super) struct Stretch {
    pub(super) id: Id,
    pub(super) len: u64,
}

pub(super) fn layout(root: &XMLFragment) -> Layout {
    let mut layout = Layout::default();
    layout.add(root.iter(), 0);
    layout
}

impl Layout {
    fn add(&mut self, values: impl Iterator<Item = Value>, level: usize) {
        for value in values {
            match value {
                Value::XMLElement(element) => self.add_element(&element, level),
                Value::XMLText(text) => {
                    let placed = Placed::Text(text.id(), stretches(&text).ok());
                    self.0.push((level, placed));
                }
                Value::Any(_)
                | Value::Doc(_)
                | Value::Array(_)
                | Value::Map(_)
                | Value::Text(_)
                | Value::XMLFragment(_)
                | Value::XMLHook(_) => self.0.push((level, Placed::Foreign)),
            }
        }
    }

    fn add_element(&mut self, element: &XMLElement, level: usize) {
        self.0.push((level, Placed::Element(element.id())));
        self.add(element.iter(), level + 1);
    }
}

pub(super) fn stretches(text: &XMLText) -> JwstCodecResult<Vec<Stretch>> {
    let mut stretches: Vec<Stretch> = Vec::new();
    for run in text.identity_runs()? {
        let len = match &run.insert {
            TextInsert::Text(text) => utf16_len(text),
            TextInsert::Embed(objects) => objects.len() as u64,
        };
        match stretches.last_mut() {
            Some(last)
                if last.id.client == run.id.client && last.id.clock + last.len == run.id.clock =>
            {
                last.len += len;
            }
            Some(_) | None => stretches.push(Stretch { id: run.id, len }),
        }
    }
    Ok(stretches)
}

#[cfg(test)]
#[path = "read_tests.rs"]
mod tests;
