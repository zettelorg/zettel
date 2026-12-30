//! Makes the server's own changes.
//!
//! y-octo has no way back once a change has begun. So an edit is made in two steps: [`plan`] finds
//! everything it touches and refuses what is not possible, and [`Plan::carry_out`] can then only
//! fail through a fault of the engine.

use std::collections::BTreeMap;
use std::ops::Range;

use y_octo::{
    Any, Doc, JwstCodecResult, Origin, TextAttributes, TransactionMut, Value, XMLElement,
    XMLFragment, XMLText,
};

use super::convert::{
    Maker, attribute_from_value, attribute_to_any, attributes_to_any, has_text, mark_to_any,
};
use super::range::{Texts, most_marks_like, texts_in};
use super::read::id_of;
use super::text::Line;
use super::writing::Change;
use crate::engine::config::{Config, TextHolders};
use crate::engine::edit::{Edit, NodePath};
use crate::engine::error::EditRefusal;
use crate::engine::limits::Limits;
use crate::engine::mark::{Mark, MarkName, MarkValue, attributes_weight};
use crate::engine::ranges::{Ranges, union};
use crate::engine::tree::{Node, TextRun, depth, weight};
use crate::engine::value::{AttrValue, OpaqueValue};

/// What has children: the document or an element.
#[derive(Debug, Clone)]
pub(super) enum Parent {
    Root(XMLFragment),
    Element(XMLElement),
}

impl Parent {
    pub(super) fn children(&self) -> Vec<Value> {
        match self {
            Self::Root(root) => root.iter().collect(),
            Self::Element(element) => element.iter().collect(),
        }
    }

    /// The children as the tree shows them.
    fn slots(&self) -> Result<Vec<Slot>, EditRefusal> {
        let mut slots: Vec<Slot> = Vec::new();
        for (start, child) in (0..).zip(self.children()) {
            match child {
                Value::XMLElement(element) => slots.push(Slot {
                    start,
                    content: Content::Element(element),
                }),
                Value::XMLText(_) => {
                    let after_text = slots.last().is_some_and(Slot::is_text);
                    if !after_text {
                        let content = Content::Text;
                        slots.push(Slot { start, content });
                    }
                }
                // The engine counts some of it as more than one child.
                Value::Any(_)
                | Value::Doc(_)
                | Value::Array(_)
                | Value::Map(_)
                | Value::Text(_)
                | Value::XMLFragment(_)
                | Value::XMLHook(_) => return Err(EditRefusal::ForeignContent),
            }
        }
        Ok(slots)
    }

    /// What the text at this index of the tree consists of.
    fn texts(&self, index: usize) -> Result<Vec<XMLText>, EditRefusal> {
        let slots = self.slots()?;
        let slot = slots.get(index).filter(|slot| slot.is_text());
        let start = slot.ok_or(EditRefusal::NoSuchText)?.start;
        let children = self.children().into_iter().zip(0..);
        let from_there = children.skip_while(|(_, index)| *index < start);
        let texts = from_there.map_while(|(child, _)| child.to_xml_text());
        Ok(texts.collect())
    }

    fn holds_text(&self, text_holders: &TextHolders) -> bool {
        match self {
            Self::Root(_) => false,
            Self::Element(element) => text_holders.contains(&element.tag_name()),
        }
    }

    fn len(&self) -> u64 {
        match self {
            Self::Root(root) => root.len(),
            Self::Element(element) => element.len(),
        }
    }

    fn find(root: &XMLFragment, path: &[usize]) -> Result<Self, EditRefusal> {
        let mut found = Self::Root(root.clone());
        for index in path {
            let slot = found.slots()?.into_iter().nth(*index);
            let Some(Content::Element(element)) = slot.map(|slot| slot.content) else {
                return Err(EditRefusal::NoSuchElement);
            };
            found = Self::Element(element);
        }
        Ok(found)
    }
}

/// One node of the tree among its siblings. Several texts in a row are one.
struct Slot {
    /// The index of the first child that belongs to it.
    start: u64,
    content: Content,
}

enum Content {
    Element(XMLElement),
    Text,
}

impl Slot {
    fn is_text(&self) -> bool {
        matches!(self.content, Content::Text)
    }
}

/// Characters of one text, in UTF-16 units.
#[derive(Debug)]
pub(super) struct TextPart {
    pub(super) text: XMLText,
    pub(super) start: u64,
    pub(super) len: u64,
}

/// A change that is known to be possible.
#[derive(Debug)]
pub(super) enum Plan<'e> {
    /// The document already is as asked.
    Nothing,
    Children {
        parent: Parent,
        start: u64,
        delete: u64,
        nodes: &'e [Node],
        /// Whether an empty text goes in as well, because the last one goes out.
        add_text: bool,
    },
    Attribute {
        element: XMLElement,
        name: &'e str,
        /// `None` takes the attribute away.
        value: Option<&'e AttrValue>,
    },
    Marks {
        parts: Vec<TextPart>,
        /// `Null` takes a mark away.
        marks: Vec<(&'e str, Any)>,
        weight: usize,
    },
    Text {
        /// One after the other.
        changes: Vec<Change>,
        weight: usize,
    },
}

pub(super) fn plan<'e>(
    doc: &Doc,
    root: &XMLFragment,
    edit: &'e Edit,
    config: &Config,
) -> Result<Plan<'e>, EditRefusal> {
    match edit {
        Edit::Insert {
            parent,
            index,
            nodes,
        } => children(root, parent, *index..*index, nodes, config),
        Edit::Replace {
            parent,
            range,
            nodes,
        } => children(root, parent, range.clone(), nodes, config),
        Edit::ReplaceAll { nodes } => {
            check_nodes(nodes, 0, &config.limits)?;
            // By the engine's count, so that foreign content goes as well.
            let parent = Parent::Root(root.clone());
            Ok(children_plan(0, parent.len(), parent, nodes, false))
        }
        Edit::SetAttribute {
            element,
            name,
            value,
        } => attribute(root, element, name, value),
        Edit::AddMark {
            range,
            mark,
            most,
            beside,
        } => {
            check_mark(mark)?;
            let parts = texts_in(doc, root, range, &Texts::ToMark(&config.mark_holders))?;
            if !most.allows(parts.iter().map(|part| part.len)) {
                return Err(EditRefusal::RangeTooLong { most: *most });
            }
            if most_marks_like(&parts, &mark.name, beside) >= most.overlap {
                return Err(EditRefusal::TooManyMarks { most: *most });
            }
            Ok(Plan::Marks {
                parts,
                marks: vec![(mark.name.as_str(), attributes_to_any(&mark.attributes))],
                weight: mark.name.as_str().len() + attributes_weight(&mark.attributes),
            })
        }
        Edit::RemoveMark { range, name } => {
            // A range can be the whole document, and the mark is on a few words of it, or on none.
            let parts = match texts_in(doc, root, range, &Texts::Carrying(name.as_str())) {
                Err(EditRefusal::EmptyRange) => return Ok(Plan::Nothing),
                other => other?,
            };
            Ok(Plan::Marks {
                parts,
                marks: vec![(name.as_str(), Any::Null)],
                weight: name.as_str().len(),
            })
        }
        Edit::ReplaceText { text, range, runs } => {
            check_runs(runs)?;
            let changed = line(root, text)?.replace(range, runs)?;
            Ok(
                changed.map_or(Plan::Nothing, |(changes, weight)| Plan::Text {
                    changes,
                    weight,
                }),
            )
        }
        Edit::FormatText { text, range, marks } => {
            let parts = line(root, text)?.part(range)?;
            if parts.is_empty() {
                return Err(EditRefusal::EmptyRange);
            }
            marks_plan(parts, marks)
        }
    }
}

/// The text at this place of the tree.
pub(super) fn line(root: &XMLFragment, path: &NodePath) -> Result<Line, EditRefusal> {
    let (index, parent) = path.0.split_last().ok_or(EditRefusal::NoSuchText)?;
    Line::new(Parent::find(root, parent)?.texts(*index)?)
}

fn marks_plan<'e>(
    parts: Vec<TextPart>,
    marks: &'e BTreeMap<MarkName, Option<MarkValue>>,
) -> Result<Plan<'e>, EditRefusal> {
    if marks.keys().any(|name| name.as_str().is_empty()) {
        return Err(EditRefusal::EmptyName);
    }
    let values = marks
        .iter()
        .filter_map(|(name, value)| Some((name, value.as_ref()?)));
    check_marks(values)?;
    let weight = |(name, value): (&MarkName, &Option<MarkValue>)| {
        name.as_str().len() + value.as_ref().map_or(0, MarkValue::weight)
    };
    let to_any = |value: &Option<MarkValue>| value.as_ref().map_or(Any::Null, mark_to_any);
    Ok(Plan::Marks {
        parts,
        weight: marks.iter().map(weight).sum(),
        marks: marks
            .iter()
            .map(|(name, value)| (name.as_str(), to_any(value)))
            .collect(),
    })
}

fn children<'e>(
    root: &XMLFragment,
    path: &NodePath,
    range: Range<usize>,
    nodes: &'e [Node],
    config: &Config,
) -> Result<Plan<'e>, EditRefusal> {
    check_nodes(nodes, path.0.len(), &config.limits)?;
    let parent = Parent::find(root, &path.0)?;
    let slots = parent.slots()?;
    let len = slots.len();
    if range.start > range.end || range.end > len {
        return Err(EditRefusal::IndexOutOfRange { len });
    }
    let index = |slot: usize| slots.get(slot).map_or(parent.len(), |slot| slot.start);
    let (start, end) = (index(range.start), index(range.end));

    let mut kept = slots.iter().enumerate();
    let keeps_text = kept.any(|(index, slot)| slot.is_text() && !range.contains(&index));
    let add_text = parent.holds_text(&config.text_holders) && !keeps_text && !has_text(nodes);
    Ok(children_plan(start, end - start, parent, nodes, add_text))
}

fn children_plan(
    start: u64,
    delete: u64,
    parent: Parent,
    nodes: &[Node],
    add_text: bool,
) -> Plan<'_> {
    if delete == 0 && nodes.is_empty() && !add_text {
        return Plan::Nothing;
    }
    Plan::Children {
        parent,
        start,
        delete,
        nodes,
        add_text,
    }
}

fn attribute<'e>(
    root: &XMLFragment,
    path: &NodePath,
    name: &'e str,
    value: &'e AttrValue,
) -> Result<Plan<'e>, EditRefusal> {
    let Parent::Element(element) = Parent::find(root, &path.0)? else {
        return Err(EditRefusal::NoSuchElement);
    };
    check_attribute(value)?;
    let current = element.get_attribute(name);
    let current = current.map_or(AttrValue::Null, |value| attribute_from_value(&value));
    if current == *value {
        return Ok(Plan::Nothing);
    }
    Ok(Plan::Attribute {
        element,
        name,
        value: (*value != AttrValue::Null).then_some(value),
    })
}

/// Whether `nodes` can go below a parent at `level`.
fn check_nodes(nodes: &[Node], level: usize, limits: &Limits) -> Result<(), EditRefusal> {
    if level + depth(nodes) > limits.nesting {
        return Err(EditRefusal::NestedTooDeeply {
            max: limits.nesting,
        });
    }
    nodes.iter().try_for_each(check_node)
}

fn check_node(node: &Node) -> Result<(), EditRefusal> {
    match node {
        Node::Element(element) if element.name.is_empty() => Err(EditRefusal::EmptyName),
        Node::Element(element) => {
            element.attributes.values().try_for_each(check_attribute)?;
            element.children.iter().try_for_each(check_node)
        }
        Node::Text(runs) => check_runs(runs),
        Node::Foreign => Err(EditRefusal::ForeignContent),
    }
}

fn check_runs(runs: &[TextRun]) -> Result<(), EditRefusal> {
    check_marks(runs.iter().flat_map(|run| &run.marks))
}

fn check_marks<'e>(
    mut marks: impl Iterator<Item = (&'e MarkName, &'e MarkValue)>,
) -> Result<(), EditRefusal> {
    match marks.find(|(_, value)| !value.fits_a_mark()) {
        Some((name, _)) => Err(EditRefusal::NumberInMark(name.as_str().to_owned())),
        None => Ok(()),
    }
}

fn check_attribute(value: &AttrValue) -> Result<(), EditRefusal> {
    match value {
        AttrValue::Opaque(OpaqueValue(value)) if value.has_nested_type() => {
            Err(EditRefusal::ForeignContent)
        }
        AttrValue::Null
        | AttrValue::Bool(_)
        | AttrValue::Number(_)
        | AttrValue::Text(_)
        | AttrValue::Opaque(_) => Ok(()),
    }
}

fn check_mark(mark: &Mark) -> Result<(), EditRefusal> {
    if mark.name.as_str().is_empty() {
        return Err(EditRefusal::EmptyName);
    }
    if mark.attributes.values().all(AttrValue::fits_a_mark) {
        Ok(())
    } else {
        let name = mark.name.as_str().to_owned();
        Err(EditRefusal::NumberInMark(name))
    }
}

impl Plan<'_> {
    /// Roughly the bytes it adds to the document, none for one that only deletes.
    pub(super) fn weight(&self) -> usize {
        const STRUCT: usize = 64;
        match self {
            Self::Nothing | Self::Attribute { value: None, .. } => 0,
            Self::Children { nodes: [], .. } => 0,
            Self::Children { nodes, .. } => STRUCT + weight(nodes),
            Self::Attribute {
                name,
                value: Some(value),
                ..
            } => STRUCT + name.len() + value.weight(),
            Self::Marks {
                parts,
                marks,
                weight,
            } => 2 * parts.len() * (STRUCT * marks.len() + weight),
            Self::Text { weight, .. } => *weight,
        }
    }

    /// The elements and texts that it deletes, without what is in them.
    pub(super) fn deleted_nodes(&self) -> Ranges {
        let Self::Children {
            parent,
            start,
            delete,
            ..
        } = self
        else {
            return Ranges::new();
        };
        let children = parent.children().into_iter().zip(0..);
        let deleted = children.filter(|(_, index)| (*start..start + delete).contains(index));
        let ids = deleted.filter_map(|(child, _)| id_of(&child));
        union(ids.map(|id| (id.client, id.clock..id.clock + 1)))
    }

    /// Makes the change in one transaction.
    pub(super) fn carry_out(self, doc: &Doc, text_holders: &TextHolders) -> JwstCodecResult<()> {
        let maker = Maker { doc, text_holders };
        let mut new = Vec::new();
        if let Self::Children {
            nodes, add_text, ..
        } = &self
        {
            // Before the transaction, which holds the lock that making nodes takes.
            new = maker.nodes(nodes)?;
            if *add_text {
                new.push(maker.text(&[])?);
            }
        }
        doc.transact_mut(Origin::new("server"), |tx| self.write(tx, new))
    }

    fn write(self, tx: &mut TransactionMut<'_>, new: Vec<Value>) -> JwstCodecResult<()> {
        match self {
            Self::Nothing => {}
            Self::Children {
                parent,
                start,
                delete,
                ..
            } => replace(tx, &parent, start, delete, new)?,
            Self::Attribute {
                element,
                name,
                value,
            } => {
                let mut element = tx.xml_element(&element)?;
                match value {
                    Some(value) => element.set_attribute(name, attribute_to_any(value))?,
                    None => element.remove_attribute(name)?,
                }
            }
            Self::Marks { parts, marks, .. } => {
                let marks = marks.into_iter();
                let marks: TextAttributes = marks.map(|(name, v)| (name.to_owned(), v)).collect();
                for part in parts {
                    let mut text = tx.xml_text(&part.text)?;
                    text.format(part.start, part.len, marks.clone())?;
                }
            }
            Self::Text { changes, .. } => {
                for (text, delta) in changes {
                    tx.xml_text(&text)?.apply_delta(&delta)?;
                }
            }
        }
        Ok(())
    }
}

fn replace(
    tx: &mut TransactionMut<'_>,
    parent: &Parent,
    start: u64,
    delete: u64,
    new: Vec<Value>,
) -> JwstCodecResult<()> {
    match parent {
        Parent::Root(root) => {
            let mut root = tx.xml_fragment(root)?;
            if delete > 0 {
                root.remove(start, delete)?;
            }
            for (index, node) in (start..).zip(new) {
                root.insert(index, node)?;
            }
        }
        Parent::Element(element) => {
            let mut element = tx.xml_element(element)?;
            if delete > 0 {
                element.remove(start, delete)?;
            }
            for (index, node) in (start..).zip(new) {
                element.insert(index, node)?;
            }
        }
    }
    Ok(())
}
