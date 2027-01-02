//! Running html5ever over untrusted markup, within a budget.
//!
//! Parsing HTML by the standard takes quadratic time and memory on some inputs: many unclosed
//! formatting elements are opened again in every later paragraph, for example. All of those need
//! deep nesting, so the parse is fed in small pieces and abandoned once the tree gets too deep or
//! too large. The caller then falls back to plain text.

use std::borrow::Cow;
use std::cell::{Cell, Ref, RefCell};

use html5ever::interface::{ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::tendril::{StrTendril, TendrilSink as _};
use html5ever::tree_builder::TreeBuilderOpts;
use html5ever::{Attribute, ParseOpts, QualName, local_name, ns, parse_document};

use super::dom::{DOCUMENT, Dom, Node, NodeData, NodeId};
use super::hoist::Hoisted;
use super::work::Work;
use crate::text::shorten;

/// Deepest nesting of elements that is converted. The conversion recurses once per level, so
/// this also bounds its use of the call stack.
pub(super) const MAX_DEPTH: usize = 150;

/// Most nodes in one document.
const MAX_NODES: usize = 500_000;

/// How much markup is parsed between two checks of the budget.
const PIECE_BYTES: usize = 1024;

/// Most comparisons between attributes. The tokenizer compares each attribute with all earlier
/// ones of its tag, so one endless tag takes quadratic time. The count is an estimate from the
/// characters that can separate attributes; it does not know which of them are inside quotes, so
/// about 23,000 words in one attribute exceed it too. Embedded pictures are taken out beforehand.
const MAX_COMPARISONS: usize = 1 << 28;

/// Units of work per byte of markup. The parser clones the attributes of an element whenever it
/// repeats it, compares formatting elements with all that are open, and searches the open elements
/// for most tags. Dense but ordinary markup needs about five units for that, and about four to be
/// converted. A unit takes at most some nanoseconds, so a body of 16 MB is given up after seconds.
const PARSING_PER_BYTE: usize = 16;
const CONVERTING_PER_BYTE: usize = 16;

/// The attributes that mean something to the conversion. The rest are dropped at once: there can be
/// millions of them.
const ATTRIBUTES: [&str; 28] = [
    "alt",
    "aria-hidden",
    "checked",
    "class",
    "color",
    "colspan",
    "data",
    "data-description",
    "data-href",
    "data-note-id",
    "data-src",
    "data-srcset",
    "data-title",
    "data-trilium-h1",
    "data-trilium-task-state",
    "data-url",
    "href",
    "id",
    "reversed",
    "role",
    "rowspan",
    "src",
    "srcset",
    "start",
    "style",
    "type",
    "url",
    "value",
];

/// What a node takes, with what it becomes. A test measures it.
pub(super) const BYTES_PER_NODE: usize = 420;

/// Why there is no document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NoDom {
    /// The markup is over the budget, or the parser would lose some of its text.
    TooComplex,
    /// The caller has not enough memory for it.
    NoRoom,
}

/// Parses the markup. `room` is how much memory the document may take.
pub(super) fn parse(html: &Hoisted<'_>, room: usize) -> Result<Dom, NoDom> {
    let options = ParseOpts {
        tree_builder: TreeBuilderOpts {
            // Otherwise the content of `<noscript>` would arrive as unparsed text.
            scripting_enabled: false,
            ..TreeBuilderOpts::default()
        },
        ..ParseOpts::default()
    };
    let size = html.html.len();
    let mut parser = parse_document(Sink::new(Work::for_markup(size, PARSING_PER_BYTE)), options);
    let mut unfinished = UnfinishedTag::default();
    let mut rest = &*html.html;
    while !rest.is_empty() {
        let (piece, remaining) = rest.split_at(rest.floor_char_boundary(PIECE_BYTES));
        rest = remaining;
        let calls_before = parser.tokenizer.sink.sink.calls.get();
        parser.process(StrTendril::from(piece));
        let sink = &parser.tokenizer.sink.sink;
        if sink.calls.get() == calls_before {
            unfinished.grow(piece);
        } else {
            unfinished.separators = 0;
        }
        if unfinished.comparisons > MAX_COMPARISONS || sink.is_over_budget() {
            return Err(NoDom::TooComplex);
        }
        if sink.nodes.borrow().len() > room / BYTES_PER_NODE {
            return Err(NoDom::NoRoom);
        }
    }
    let (nodes, hides_words) = parser.finish();
    if hides_words {
        return Err(NoDom::TooComplex);
    }
    let mut dom = Dom {
        nodes,
        work: Work::for_markup(html.size, CONVERTING_PER_BYTE),
    };
    // Nodes can move with everything below them, so the depths seen while parsing are not final.
    if depth_of(&dom) > MAX_DEPTH || dom.subtree(DOCUMENT).any(|id| drops_text(dom.tag(id))) {
        return Err(NoDom::TooComplex);
    }
    for node in &mut dom.nodes {
        restore(node, html);
    }
    Ok(dom)
}

/// The formatting elements of the HTML standard: left open at the end of a paragraph, they are
/// opened again in the next one.
fn is_reopened(tag: &str) -> bool {
    matches!(
        tag,
        "a" | "b"
            | "big"
            | "code"
            | "em"
            | "font"
            | "i"
            | "nobr"
            | "s"
            | "small"
            | "strike"
            | "strong"
            | "tt"
            | "u"
    )
}

/// Elements in which the HTML standard has parsers drop text. Trilium writes neither.
fn drops_text(tag: &str) -> bool {
    matches!(tag, "frameset" | "template")
}

/// Whether the tokenizer says with this that it takes words for attributes, which nothing would show: another tag begins in
/// one, or the markup ends in it. [`keep_words`](super::instructions::keep_words) has made text of those before, but it
/// cannot always know in which element the parser is.
fn hides_words(error: &str) -> bool {
    let (is_end, state) = match error.strip_prefix("Saw EOF in state ") {
        Some(state) => (true, state),
        None => match error.strip_prefix("Saw < in state ") {
            Some(state) => (false, state),
            None => return false,
        },
    };
    let is = |names: &[&str]| names.contains(&state);
    is(&["BeforeAttributeName", "AttributeName", "AfterAttributeName"])
        || is_end
            && (is(&[
                "TagName",
                "AfterAttributeValueQuoted",
                "SelfClosingStartTag",
            ]) || state.starts_with("AttributeValue"))
}

/// Puts embedded content back into text and images, the only places where it is of use.
fn restore(node: &mut Node, html: &Hoisted<'_>) {
    match &mut node.data {
        NodeData::Text(text) => {
            if let Some(restored) = html.restore(text) {
                *text = restored;
            }
        }
        NodeData::Element { name, attributes } if matches!(&*name.local, "img" | "source") => {
            for attribute in attributes {
                if let Some(restored) = html.restore(&attribute.value) {
                    attribute.value = restored.into();
                }
            }
        }
        NodeData::Element { .. } | NodeData::Document | NodeData::Comment(_) => {}
    }
}

/// Estimates the work the tokenizer does on tags that span several pieces.
#[derive(Debug, Default)]
struct UnfinishedTag {
    /// Possible attributes of the current tag.
    separators: usize,
    /// Comparisons so far, over all tags.
    comparisons: usize,
}

impl UnfinishedTag {
    fn grow(&mut self, piece: &str) {
        let is_separator =
            |byte: &u8| byte.is_ascii_whitespace() || matches!(byte, b'/' | b'=' | b'"' | b'\'');
        let more = piece
            .as_bytes()
            .iter()
            .copied()
            .filter(is_separator)
            .count();
        self.separators += more;
        self.comparisons = self
            .comparisons
            .saturating_add(self.separators.saturating_mul(more));
    }
}

fn depth_of(dom: &Dom) -> usize {
    let mut deepest = 0;
    let mut depths = vec![0; dom.nodes.len()];
    for id in dom.subtree(DOCUMENT) {
        let parent = dom.node(id).and_then(|node| node.parent);
        let depth = parent
            .and_then(|parent| depths.get(parent))
            .map_or(0, |depth| depth + 1);
        if let Some(own) = depths.get_mut(id) {
            *own = depth;
        }
        deepest = deepest.max(depth);
    }
    deepest
}

/// Builds the [`Dom`] as html5ever dictates.
#[derive(Debug)]
struct Sink {
    nodes: RefCell<Vec<Node>>,
    deepest: Cell<usize>,
    /// The depth of the node added last, which is near enough to where the parser is.
    depth: Cell<usize>,
    work: Work,
    /// The most attributes of any formatting element so far.
    most_attributes: Cell<usize>,
    /// Counts the parser's calls, to notice when it is busy inside one endless tag.
    calls: Cell<usize>,
    hides_words: Cell<bool>,
    /// Stands in for the name of a node that is not an element. The parser never asks for one.
    no_name: RefCell<QualName>,
}

impl Sink {
    fn new(work: Work) -> Self {
        Self {
            work,
            depth: Cell::new(0),
            most_attributes: Cell::new(0),
            nodes: RefCell::new(vec![new_node(NodeData::Document)]),
            deepest: Cell::new(0),
            calls: Cell::new(0),
            hides_words: Cell::new(false),
            no_name: RefCell::new(QualName::new(None, ns!(), local_name!(""))),
        }
    }
}

fn new_node(data: NodeData) -> Node {
    Node {
        data,
        depth: 0,
        parent: None,
        previous: None,
        next: None,
        first_child: None,
        last_child: None,
    }
}

impl Sink {
    fn is_over_budget(&self) -> bool {
        self.work.is_exceeded()
            || self.deepest.get() > MAX_DEPTH
            || self.nodes.borrow().len() > MAX_NODES
    }

    /// Charges what an element with this many attributes costs the parser. It compares a formatting
    /// element with all formatting elements that are open, and sorts the attributes of both for
    /// each of them.
    fn charge_element(&self, tag: &str, attributes: usize) {
        let own = 1 + attributes;
        if !is_reopened(tag) {
            self.work.charge(own);
            return;
        }
        let most = self.most_attributes.get().max(own);
        self.most_attributes.set(most);
        self.work
            .charge((own + most).saturating_mul(1 + self.depth.get()));
    }

    fn create(&self, data: NodeData) -> NodeId {
        let mut nodes = self.nodes.borrow_mut();
        nodes.push(new_node(data));
        nodes.len() - 1
    }

    fn edit(&self, id: NodeId, change: impl FnOnce(&mut Node)) {
        if let Some(node) = self.nodes.borrow_mut().get_mut(id) {
            change(node);
        }
    }

    fn read<T>(&self, id: NodeId, field: impl FnOnce(&Node) -> Option<T>) -> Option<T> {
        self.nodes.borrow().get(id).and_then(field)
    }

    fn detach(&self, id: NodeId) {
        let mut links = (None, None, None);
        self.edit(id, |node| {
            links = (node.parent.take(), node.previous.take(), node.next.take());
        });
        let (parent, previous, next) = links;
        match previous {
            Some(previous) => self.edit(previous, |node| node.next = next),
            None => self.edit_parent(parent, |node| node.first_child = next),
        }
        match next {
            Some(next) => self.edit(next, |node| node.previous = previous),
            None => self.edit_parent(parent, |node| node.last_child = previous),
        }
    }

    fn edit_parent(&self, parent: Option<NodeId>, change: impl FnOnce(&mut Node)) {
        if let Some(parent) = parent {
            self.edit(parent, change);
        }
    }

    /// Puts a node into `parent`, before `next` or at the end.
    fn insert(&self, parent: NodeId, next: Option<NodeId>, child: NodeOrText<NodeId>) {
        // Before looking at the neighbours, because the node may be one of them.
        if let NodeOrText::AppendNode(child) = &child {
            self.detach(*child);
        }
        let previous = match next {
            Some(next) => self.read(next, |node| node.previous),
            None => self.read(parent, |node| node.last_child),
        };
        let child = match child {
            NodeOrText::AppendNode(child) => child,
            NodeOrText::AppendText(text) => {
                if previous.is_some_and(|previous| self.extend_text(previous, &text)) {
                    return;
                }
                self.create(NodeData::Text(text.to_string()))
            }
        };
        let depth = self.read(parent, |node| Some(node.depth + 1)).unwrap_or(1);
        self.deepest.set(self.deepest.get().max(depth));
        self.depth.set(depth);
        self.edit(child, |node| {
            node.depth = depth;
            node.parent = Some(parent);
            node.previous = previous;
            node.next = next;
        });
        match previous {
            Some(previous) => self.edit(previous, |node| node.next = Some(child)),
            None => self.edit(parent, |node| node.first_child = Some(child)),
        }
        match next {
            Some(next) => self.edit(next, |node| node.previous = Some(child)),
            None => self.edit(parent, |node| node.last_child = Some(child)),
        }
    }

    /// Appends to an existing text node. Returns whether `id` is one.
    fn extend_text(&self, id: NodeId, more: &str) -> bool {
        match self
            .nodes
            .borrow_mut()
            .get_mut(id)
            .map(|node| &mut node.data)
        {
            Some(NodeData::Text(text)) => {
                text.push_str(more);
                true
            }
            Some(NodeData::Element { .. } | NodeData::Document | NodeData::Comment(_)) | None => {
                false
            }
        }
    }

    fn count_call(&self) {
        self.calls.set(self.calls.get() + 1);
    }
}

impl TreeSink for Sink {
    type Handle = NodeId;
    /// Also whether some words are in none of them.
    type Output = (Vec<Node>, bool);
    type ElemName<'a> = Ref<'a, QualName>;

    fn finish(self) -> (Vec<Node>, bool) {
        (self.nodes.into_inner(), self.hides_words.get())
    }

    fn parse_error(&self, message: Cow<'static, str>) {
        if hides_words(&message) {
            self.hides_words.set(true);
        }
    }

    fn get_document(&self) -> NodeId {
        DOCUMENT
    }

    fn elem_name<'a>(&'a self, target: &'a NodeId) -> Ref<'a, QualName> {
        self.count_call();
        // One of these for each open element is what an end tag without a start costs.
        self.work.charge(1);
        let name = Ref::filter_map(self.nodes.borrow(), |nodes| {
            match nodes.get(*target).map(|node| &node.data) {
                Some(NodeData::Element { name, .. }) => Some(name),
                Some(NodeData::Document | NodeData::Text(_) | NodeData::Comment(_)) | None => None,
            }
        });
        name.unwrap_or_else(|_| self.no_name.borrow())
    }

    fn create_element(
        &self,
        name: QualName,
        mut attributes: Vec<Attribute>,
        _flags: ElementFlags,
    ) -> NodeId {
        self.count_call();
        self.charge_element(&name.local, attributes.len());
        attributes.retain(|attribute| ATTRIBUTES.contains(&&*attribute.name.local));
        attributes.shrink_to_fit();
        self.create(NodeData::Element { name, attributes })
    }

    fn create_comment(&self, text: StrTendril) -> NodeId {
        self.count_call();
        self.create(NodeData::Comment(shorten(text.trim())))
    }

    fn create_pi(&self, _target: StrTendril, data: StrTendril) -> NodeId {
        self.create(NodeData::Comment(shorten(data.trim())))
    }

    fn append(&self, parent: &NodeId, child: NodeOrText<NodeId>) {
        self.count_call();
        self.insert(*parent, None, child);
    }

    fn append_before_sibling(&self, sibling: &NodeId, child: NodeOrText<NodeId>) {
        if let Some(parent) = self.read(*sibling, |node| node.parent) {
            self.insert(parent, Some(*sibling), child);
        }
    }

    fn append_based_on_parent_node(
        &self,
        element: &NodeId,
        previous_element: &NodeId,
        child: NodeOrText<NodeId>,
    ) {
        match self.read(*element, |node| node.parent) {
            Some(_) => self.append_before_sibling(element, child),
            None => self.append(previous_element, child),
        }
    }

    fn append_doctype_to_document(&self, _: StrTendril, _: StrTendril, _: StrTendril) {}

    /// A `<template>`'s content is kept as ordinary children. The page is refused afterwards.
    fn get_template_contents(&self, target: &NodeId) -> NodeId {
        *target
    }

    fn same_node(&self, x: &NodeId, y: &NodeId) -> bool {
        self.work.charge(1);
        x == y
    }

    fn set_quirks_mode(&self, _mode: QuirksMode) {}

    /// Only concerns repeated `<html>` and `<body>` tags, whose attributes are never read.
    fn add_attrs_if_missing(&self, _target: &NodeId, _attributes: Vec<Attribute>) {}

    fn remove_from_parent(&self, target: &NodeId) {
        self.detach(*target);
    }

    fn reparent_children(&self, node: &NodeId, new_parent: &NodeId) {
        while let Some(child) = self.read(*node, |node| node.first_child) {
            self.insert(*new_parent, None, NodeOrText::AppendNode(child));
        }
    }
}
