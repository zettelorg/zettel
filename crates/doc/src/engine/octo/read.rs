//! Reads the content of a document.

use y_octo::{
    Doc, Id, JwstCodecError, JwstCodecResult, TextInsert, Transaction, Value, XMLElement,
    XMLFragment, XMLText,
};

use super::convert::{append_delta, attribute_from_value};
use crate::engine::tree::{Element, Node};
use crate::engine::update::utf16_len;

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

/// Whether elements are inside each other more than `max` deep. It goes no further than that, so
/// a document of any depth is safe to ask about.
pub(super) fn nests_deeper_than(
    doc: &Doc,
    root: &XMLFragment,
    max: usize,
) -> JwstCodecResult<bool> {
    doc.transact(|tx| {
        for child in tx.xml_fragment(root)?.iter() {
            if element_is_deeper_than(tx, &child, max)? {
                return Ok(true);
            }
        }
        Ok(false)
    })?
}

fn element_is_deeper_than(
    tx: &Transaction<'_>,
    value: &Value,
    levels: usize,
) -> JwstCodecResult<bool> {
    let Some(element) = value.to_xml_element() else {
        return Ok(false);
    };
    let Some(levels) = levels.checked_sub(1) else {
        return Ok(true);
    };
    for child in tx.xml_element(&element)?.iter() {
        if element_is_deeper_than(tx, &child, levels)? {
            return Ok(true);
        }
    }
    Ok(false)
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
struct Stretch {
    id: Id,
    len: u64,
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

fn stretches(text: &XMLText) -> JwstCodecResult<Vec<Stretch>> {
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
