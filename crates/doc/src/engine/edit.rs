//! Changes the server makes itself.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use super::anchor::{RangeLimit, TextRange};
use super::mark::{Mark, MarkName, MarkValue};
use super::tree::{Node, TextRun};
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

/// A place in a text of the document, as the [`Tree`](super::Tree) shows it. It is good for that tree alone: an
/// [`Anchor`](super::Anchor) stays with its letter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextPlace {
    /// The way to a [`Node::Text`].
    pub text: NodePath,
    /// In UTF-16 units from the start of this text, never inside a character.
    pub offset: usize,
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
    /// Puts `runs` in the place of a part of a text, with the marks that they have and no others.
    /// Without any runs it deletes that part.
    ///
    /// Use it instead of [`Edit::Replace`] when a part of the text stays, because somebody may be
    /// typing there. What they type before or behind the range at the same moment stays on its side
    /// of the new text, and what they type inside it stays next to it. Only at the front of a range
    /// of one character, or of none, can it land on either side.
    ReplaceText {
        /// The way to a [`Node::Text`]. A line with breaks or mentions in it has several.
        text: NodePath,
        /// In UTF-16 units from the start of this text, never inside a character.
        range: Range<usize>,
        runs: Vec<TextRun>,
    },
    /// Puts marks on a part of a text and takes others off. The text itself stays, and so do the
    /// marks that are not named.
    FormatText {
        /// The way to a [`Node::Text`], as above.
        text: NodePath,
        /// In UTF-16 units, as above.
        range: Range<usize>,
        /// `None` takes the mark off.
        marks: BTreeMap<MarkName, Option<MarkValue>>,
    },
    /// Puts a mark on text. Yjs stores marks on text only: one over a mention does nothing.
    AddMark {
        range: TextRange,
        mark: Mark,
        /// More text than this is refused with [`EditRefusal::RangeTooLong`](super::EditRefusal::RangeTooLong).
        most: RangeLimit,
        /// Which marks of its type count against [`RangeLimit::overlap`].
        beside: Beside,
    },
    /// Takes the mark with this name off the text, wherever in the range it is. Nothing is written into a
    /// text that does not have it, so [`TextRange::everything`] takes it off a whole document.
    RemoveMark { range: TextRange, name: MarkName },
}

/// The marks of the type of a new one that count as lying on the same letter with it. Whoever puts the mark on
/// knows which of them stand for something: one that stands for nothing is in the text until it is taken off,
/// and takes no room from one that does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Beside {
    /// Each of them.
    Every,
    /// Those with these names, and no other.
    Only(BTreeSet<MarkName>),
}

impl Beside {
    /// Whether the mark with this name counts.
    pub(super) fn counts(&self, name: &str) -> bool {
        match self {
            Self::Every => true,
            Self::Only(names) => names.contains(name),
        }
    }
}

impl Edit {
    /// Whether it means something else, or nothing, once the document has changed. A mark does not:
    /// anchors stay with their text.
    pub(super) fn depends_on_paths(&self) -> bool {
        match self {
            Self::Insert { .. }
            | Self::Replace { .. }
            | Self::ReplaceAll { .. }
            | Self::SetAttribute { .. }
            | Self::ReplaceText { .. }
            | Self::FormatText { .. } => true,
            Self::AddMark { .. } | Self::RemoveMark { .. } => false,
        }
    }
}
