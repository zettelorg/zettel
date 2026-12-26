//! Values and nodes, from y-octo's types to ours and back.

use std::collections::BTreeMap;

use y_octo::{
    Any, Doc, JwstCodecResult, TextAttributes, TextDelta, TextDeltaOp, TextInsert, Value,
};

use crate::engine::config::TextHolders;
use crate::engine::mark::{MarkName, MarkValue, Marks};
use crate::engine::tree::{Element, Node, TextRun};
use crate::engine::value::{AttrValue, Attributes, OpaqueValue, RawValue};

/// Unicode's stand-in for an object inside text.
const OBJECT: &str = "\u{fffc}";

/// Where a value was stored.
#[derive(Clone, Copy)]
enum Origin {
    /// In an attribute of an element, where every kind of value has a form of its own.
    Element,
    /// In a mark, as JSON. y-octo reads the integers there as `BigInt64` when they are negative.
    Mark,
}

fn raw_from_any(any: &Any, origin: Origin) -> RawValue {
    match any {
        Any::Undefined => RawValue::Undefined,
        Any::Null => RawValue::Null,
        Any::Integer(value) => RawValue::Integer(*value),
        Any::Float32(value) => RawValue::Float32(value.0.to_bits()),
        Any::Float64(value) => RawValue::Float64(value.0.to_bits()),
        Any::BigInt64(value) => match (origin, i32::try_from(*value)) {
            (Origin::Mark, Ok(integer)) => RawValue::Integer(integer),
            (Origin::Mark, Err(_)) | (Origin::Element, _) => RawValue::BigInt(*value),
        },
        Any::False => RawValue::Bool(false),
        Any::True => RawValue::Bool(true),
        Any::String(text) => RawValue::Text(text.clone()),
        Any::Object(entries) => {
            let entry = |(key, value): (&String, &Any)| (key.clone(), raw_from_any(value, origin));
            RawValue::Object(entries.iter().map(entry).collect())
        }
        Any::Array(values) => RawValue::List(
            values
                .iter()
                .map(|value| raw_from_any(value, origin))
                .collect(),
        ),
        Any::Binary(bytes) => RawValue::Bytes(bytes.clone()),
    }
}

fn any_from_raw(raw_value: &RawValue) -> Any {
    match raw_value {
        // A nested type is refused before anything is written.
        RawValue::Undefined | RawValue::NestedType => Any::Undefined,
        RawValue::Null => Any::Null,
        RawValue::Bool(value) => Any::from(*value),
        RawValue::Integer(value) => Any::Integer(*value),
        RawValue::Float32(bits) => Any::Float32(f32::from_bits(*bits).into()),
        RawValue::Float64(bits) => Any::Float64(f64::from_bits(*bits).into()),
        RawValue::BigInt(value) => Any::BigInt64(*value),
        RawValue::Text(text) => Any::String(text.clone()),
        RawValue::List(values) => Any::Array(values.iter().map(any_from_raw).collect()),
        RawValue::Object(entries) => object(entries, any_from_raw),
        RawValue::Bytes(bytes) => Any::Binary(bytes.clone()),
    }
}

fn object<V>(entries: &BTreeMap<String, V>, to_any: impl Fn(&V) -> Any) -> Any {
    let entries = entries
        .iter()
        .map(|(key, value)| (key.clone(), to_any(value)));
    Any::Object(Box::new(entries.collect()))
}

pub(super) fn attribute_from_value(value: &Value) -> AttrValue {
    AttrValue::from_raw(value.to_any().map_or(RawValue::NestedType, |any| {
        raw_from_any(&any, Origin::Element)
    }))
}

pub(super) fn attribute_to_any(value: &AttrValue) -> Any {
    match value {
        AttrValue::Null => Any::Null,
        AttrValue::Bool(value) => Any::from(*value),
        // It picks the same form for each number as lib0 does.
        AttrValue::Number(number) => Any::from(number.as_f64()),
        AttrValue::Text(text) => Any::String(text.clone()),
        AttrValue::Opaque(OpaqueValue(value)) => any_from_raw(value),
    }
}

pub(super) fn mark_to_any(value: &MarkValue) -> Any {
    match value {
        MarkValue::Attributes(attributes) => attributes_to_any(attributes),
        MarkValue::Opaque(OpaqueValue(value)) => any_from_raw(value),
    }
}

pub(super) fn attributes_to_any(attributes: &Attributes) -> Any {
    object(attributes, attribute_to_any)
}

fn mark_from_any(any: &Any) -> MarkValue {
    match raw_from_any(any, Origin::Mark) {
        RawValue::Object(entries) => {
            let entry = |(key, value)| (key, AttrValue::from_raw(value));
            MarkValue::Attributes(entries.into_iter().map(entry).collect())
        }
        value @ (RawValue::Undefined
        | RawValue::Null
        | RawValue::Bool(_)
        | RawValue::Integer(_)
        | RawValue::Float32(_)
        | RawValue::Float64(_)
        | RawValue::BigInt(_)
        | RawValue::Text(_)
        | RawValue::List(_)
        | RawValue::Bytes(_)
        | RawValue::NestedType) => MarkValue::Opaque(OpaqueValue(value)),
    }
}

/// Neighbouring pieces with equal marks become one run: how a text is cut up depends on who typed
/// it when, and means nothing.
pub(super) fn append_delta(runs: &mut Vec<TextRun>, delta: TextDelta) {
    for op in delta {
        let TextDeltaOp::Insert { insert, format } = op else {
            continue;
        };
        let text = match insert {
            TextInsert::Text(text) => text,
            TextInsert::Embed(objects) => OBJECT.repeat(objects.len()),
        };
        let mark = |(name, value): (String, Any)| (MarkName::stored(name), mark_from_any(&value));
        let marks: Marks = format.into_iter().flatten().map(mark).collect();
        append_run(runs, &text, &marks);
    }
}

pub(super) fn append_run(runs: &mut Vec<TextRun>, text: &str, marks: &Marks) {
    match runs.last_mut() {
        _ if text.is_empty() => {}
        Some(last) if last.marks == *marks => last.text.push_str(text),
        Some(_) | None => runs.push(TextRun {
            text: text.to_owned(),
            marks: marks.clone(),
        }),
    }
}

pub(super) fn delta_from_run(run: &TextRun) -> TextDeltaOp {
    let mark =
        |(name, value): (&MarkName, &MarkValue)| (name.as_str().to_owned(), mark_to_any(value));
    let format: TextAttributes = run.marks.iter().map(mark).collect();
    TextDeltaOp::Insert {
        insert: TextInsert::Text(run.text.clone()),
        format: (!format.is_empty()).then_some(format),
    }
}

/// Makes nodes in a document without putting them anywhere. Those that are never inserted stay in
/// memory for as long as the document does, so refuse an edit before this.
///
/// Every call takes the document's lock, so none may run inside a transaction.
pub(super) struct Maker<'a> {
    pub(super) doc: &'a Doc,
    pub(super) text_holders: &'a TextHolders,
}

impl Maker<'_> {
    /// Neighbouring texts become one, the way browsers store them.
    pub(super) fn nodes(&self, nodes: &[Node]) -> JwstCodecResult<Vec<Value>> {
        let are_texts = |a: &Node, b: &Node| matches!((a, b), (Node::Text(_), Node::Text(_)));
        let mut made = Vec::with_capacity(nodes.len());
        for group in nodes.chunk_by(are_texts) {
            match group {
                [Node::Element(element)] => made.push(self.element(element)?),
                // Refused before anything is written.
                [Node::Foreign] => {}
                texts => made.push(self.text(texts)?),
            }
        }
        Ok(made)
    }

    fn element(&self, element: &Element) -> JwstCodecResult<Value> {
        let mut new = self.doc.create_xml_element(element.name.as_str())?;
        let has_value = |(_, value): &(&String, &AttrValue)| **value != AttrValue::Null;
        for (name, value) in element.attributes.iter().filter(has_value) {
            new.set_attribute(name.as_str(), attribute_to_any(value))?;
        }
        for child in self.nodes(&element.children)? {
            new.push(child)?;
        }
        if self.text_holders.contains(&element.name) && !has_text(&element.children) {
            new.push(self.text(&[])?)?;
        }
        Ok(Value::XMLElement(new))
    }

    /// One text with the runs of all `texts`.
    pub(super) fn text(&self, texts: &[Node]) -> JwstCodecResult<Value> {
        let runs = texts.iter().flat_map(|node| match node {
            Node::Text(runs) => runs.as_slice(),
            Node::Element(_) | Node::Foreign => &[],
        });
        let runs = runs.filter(|run| !run.text.is_empty());
        let mut new = self.doc.create_xml_text()?;
        new.apply_delta(&runs.map(delta_from_run).collect::<Vec<_>>())?;
        Ok(Value::XMLText(new))
    }
}

pub(super) fn has_text(nodes: &[Node]) -> bool {
    nodes.iter().any(|node| matches!(node, Node::Text(_)))
}
