//! Changes the server makes itself.

use std::ops::Range;

use super::anchor::TextRange;
use super::mark::{Mark, MarkName};
use super::tree::Node;
use super::value::AttrValue;

/// The way to a node: the index to take at each level, from the top. An empty path is the document.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NodePath(pub Vec<usize>);

impl NodePath {
    /// The document itself, the parent of everything at the top.
    pub const ROOT: Self = Self(Vec::new());
}

impl<const N: usize> From<[usize; N]> for NodePath {
    fn from(path: [usize; N]) -> Self {
        Self(path.to_vec())
    }
}

/// One change. It is made completely or, when the engine refuses it, not at all.
///
/// Paths and indexes are those of the [`Tree`](super::Tree) it was planned from. Elements that have to
/// have a text, by the [`TextHolders`](super::TextHolders), get an empty one if they would be left
/// without.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    /// Puts `nodes` into `parent`, before the child at `index`.
    Insert {
        parent: NodePath,
        index: usize,
        nodes: Vec<Node>,
    },
    /// Puts `nodes` in the place of the children in `range`. Without any nodes it deletes them.
    Replace {
        parent: NodePath,
        range: Range<usize>,
        nodes: Vec<Node>,
    },
    /// Deletes everything and starts over with `nodes`. What others insert at the top at the same
    /// moment stays.
    ReplaceAll { nodes: Vec<Node> },
    /// Sets an attribute of an element, or removes it with [`AttrValue::Null`].
    SetAttribute {
        element: NodePath,
        name: String,
        value: AttrValue,
    },
    /// Puts a mark on text. Yjs stores marks on text only: one over a mention does nothing.
    AddMark { range: TextRange, mark: Mark },
    /// Takes the mark with this name off the text.
    RemoveMark { range: TextRange, name: MarkName },
}

impl Edit {
    /// Whether it means something else, or nothing, once the document has changed. A mark does not:
    /// anchors stay with their text.
    pub(super) fn depends_on_paths(&self) -> bool {
        match self {
            Self::Insert { .. }
            | Self::Replace { .. }
            | Self::ReplaceAll { .. }
            | Self::SetAttribute { .. } => true,
            Self::AddMark { .. } | Self::RemoveMark { .. } => false,
        }
    }
}
