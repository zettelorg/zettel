//! The content of a document as a plain tree.
//!
//! It knows elements, text and marks, and nothing about what they mean: turning them into blocks
//! is the job of another module.

use std::sync::atomic::{AtomicU64, Ordering};

use super::mark::{MarkName, MarkValue, Marks, attributes_weight};
use super::value::{AttrValue, Attributes};

/// Everything in a document, from the top.
///
/// Two trees are equal when their content is, whenever they were read.
#[derive(Debug, Clone, Default)]
pub struct Tree {
    pub children: Vec<Node>,
    pub(super) revision: Revision,
}

/// Which state of which document a tree shows. Any change makes a new one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Revision(u64);

impl Revision {
    /// One that no document has had, in this process.
    pub(super) fn next() -> Self {
        static LAST: AtomicU64 = AtomicU64::new(0);
        Self(LAST.fetch_add(1, Ordering::Relaxed) + 1)
    }
}

impl Tree {
    /// The state that [`DocEngine::edit`](super::DocEngine::edit) has to find.
    #[must_use]
    pub fn revision(&self) -> Revision {
        self.revision
    }
}

/// A tree that was not read from a document, and so fits none.
impl From<Vec<Node>> for Tree {
    fn from(children: Vec<Node>) -> Self {
        Self {
            children,
            revision: Revision::default(),
        }
    }
}

impl PartialEq for Tree {
    fn eq(&self, other: &Self) -> bool {
        self.children == other.children
    }
}

impl Eq for Tree {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    Element(Element),
    /// All the text up to the next element. It may be empty. Yjs can hold it in several pieces,
    /// which are one node here, and offsets in it count UTF-16 units through all of them. When it
    /// comes from a document, no two neighbouring runs have the same marks.
    Text(Vec<TextRun>),
    /// Something no editor writes: a value or a Yjs type that is neither an element nor text. Only
    /// a crafted update makes one. It takes up an index and cannot be written.
    Foreign,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    pub name: String,
    pub attributes: Attributes,
    pub children: Vec<Node>,
}

/// Text with the same marks throughout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextRun {
    /// A value inside the text, which only a crafted update makes, reads as U+FFFC.
    pub text: String,
    pub marks: Marks,
}

impl Element {
    #[must_use]
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            attributes: Attributes::new(),
            children: Vec::new(),
        }
    }

    #[must_use]
    pub fn with_attribute(mut self, name: &str, value: impl Into<AttrValue>) -> Self {
        self.attributes.insert(name.to_owned(), value.into());
        self
    }

    #[must_use]
    pub fn with_child(mut self, child: impl Into<Node>) -> Self {
        self.children.push(child.into());
        self
    }
}

impl TextRun {
    #[must_use]
    pub fn new(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            marks: Marks::new(),
        }
    }

    #[must_use]
    pub fn with_mark(mut self, name: MarkName, attributes: Attributes) -> Self {
        self.marks.insert(name, MarkValue::Attributes(attributes));
        self
    }
}

impl From<Element> for Node {
    fn from(element: Element) -> Self {
        Self::Element(element)
    }
}

impl From<TextRun> for Node {
    fn from(run: TextRun) -> Self {
        Self::Text(vec![run])
    }
}

impl Tree {
    /// The text alone. Texts inside the same element follow each other directly, as the two around
    /// a mention do; texts of different elements are on lines of their own.
    #[must_use]
    pub fn plain_text(&self) -> String {
        let mut out = PlainText::default();
        out.append(&self.children);
        out.text
    }
}

#[derive(Default)]
struct PlainText {
    text: String,
    /// Whether the last text belongs to an element other than the next one.
    line_ended: bool,
}

impl PlainText {
    fn append(&mut self, siblings: &[Node]) {
        for node in siblings {
            match node {
                Node::Element(element) if element.children.is_empty() => {}
                Node::Element(element) => {
                    self.end_line();
                    self.append(&element.children);
                    self.end_line();
                }
                Node::Text(runs) => self.append_text(runs),
                Node::Foreign => {}
            }
        }
    }

    fn end_line(&mut self) {
        self.line_ended = !self.text.is_empty();
    }

    fn append_text(&mut self, runs: &[TextRun]) {
        for run in runs.iter().filter(|run| !run.text.is_empty()) {
            if std::mem::take(&mut self.line_ended) {
                self.text.push('\n');
            }
            self.text.push_str(&run.text);
        }
    }
}

/// How many elements are inside each other at the deepest point.
pub(super) fn depth(nodes: &[Node]) -> usize {
    let below = |node: &Node| match node {
        Node::Element(element) => 1 + depth(&element.children),
        Node::Text(_) | Node::Foreign => 0,
    };
    nodes.iter().map(below).max().unwrap_or(0)
}

/// What a struct takes besides its content, roughly.
const STRUCT: usize = 32;

/// Roughly the bytes `nodes` take in a document, and never much less than they do.
pub(super) fn weight(nodes: &[Node]) -> usize {
    let node = |node: &Node| match node {
        Node::Element(element) => {
            let attributes = attributes_weight(&element.attributes);
            let structs = STRUCT * (1 + element.attributes.len());
            structs + element.name.len() + attributes + weight(&element.children)
        }
        Node::Text(runs) => STRUCT + runs_weight(runs),
        Node::Foreign => STRUCT,
    };
    nodes.iter().map(node).sum()
}

pub(super) fn runs_weight(runs: &[TextRun]) -> usize {
    let mark = |(name, value): (&MarkName, &MarkValue)| {
        // A format marker where it starts and one where it ends.
        2 * (name.as_str().len() + STRUCT) + value.weight()
    };
    let run = |run: &TextRun| STRUCT + run.text.len() + run.marks.iter().map(mark).sum::<usize>();
    let runs = runs.iter().filter(|run| !run.text.is_empty());
    runs.map(run).sum()
}

#[cfg(test)]
#[path = "tree_tests.rs"]
mod tests;
