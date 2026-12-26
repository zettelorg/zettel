//! Reads the content of a document.

use y_octo::{Doc, JwstCodecResult, Transaction, Value, XMLFragment};

use super::convert::{append_delta, attribute_from_value};
use crate::engine::tree::{Element, Node, Tree};

/// Recursion is safe here because no document in an engine nests deeper than its limit.
pub(super) fn tree(doc: &Doc, root: &XMLFragment) -> JwstCodecResult<Tree> {
    doc.transact(|tx| {
        let children = tx.xml_fragment(root)?.iter();
        Ok(Tree {
            children: nodes(tx, children)?,
        })
    })?
}

/// Neighbouring texts become one node. When two people start typing in an empty block at the same
/// time, each of them may add a text, and it reads as one all the same.
fn nodes(tx: &Transaction<'_>, values: impl Iterator<Item = Value>) -> JwstCodecResult<Vec<Node>> {
    let mut nodes = Vec::new();
    for value in values {
        match value {
            Value::XMLElement(element) => {
                let element = tx.xml_element(&element)?;
                let attribute = |(name, value)| (name, attribute_from_value(&value));
                nodes.push(Node::Element(Element {
                    name: element.tag_name().to_string(),
                    attributes: element.attributes().into_iter().map(attribute).collect(),
                    children: self::nodes(tx, element.iter())?,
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
