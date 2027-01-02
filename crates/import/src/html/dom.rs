//! A parsed document held in one vector, so that neither building nor dropping a deeply nested
//! tree uses the call stack.

use html5ever::{Attribute, QualName, ns};

use super::work::Work;

/// An index into [`Dom::nodes`].
pub(super) type NodeId = usize;

/// Longest `class` or `style` that is looked at.
const MAX_SEARCHED_BYTES: usize = 1024;

/// The document node.
pub(super) const DOCUMENT: NodeId = 0;

#[derive(Debug)]
pub(super) struct Dom {
    pub(super) nodes: Vec<Node>,
    /// What the conversion may still spend. The methods here charge for what they look at and for
    /// what they hand out, since the caller will look at that.
    pub(super) work: Work,
}

#[derive(Debug)]
pub(super) struct Node {
    pub(super) data: NodeData,
    pub(super) depth: usize,
    pub(super) parent: Option<NodeId>,
    pub(super) previous: Option<NodeId>,
    pub(super) next: Option<NodeId>,
    pub(super) first_child: Option<NodeId>,
    pub(super) last_child: Option<NodeId>,
}

#[derive(Debug)]
pub(super) enum NodeData {
    Document,
    Element {
        name: QualName,
        attributes: Vec<Attribute>,
    },
    Text(String),
    /// The start of a comment. Its text is not content, but may be missed.
    Comment(String),
}

impl Dom {
    pub(super) fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(id)
    }

    /// Ends before the last one if the budget is spent, as every walk here: whoever has walked asks for that before they use what they
    /// found.
    pub(super) fn children(&self, id: NodeId) -> impl Iterator<Item = NodeId> {
        std::iter::successors(self.node(id).and_then(|node| node.first_child), |child| {
            self.step()?;
            self.node(*child).and_then(|node| node.next)
        })
    }

    /// Charges for one more node of a walk. `None` if there is nothing left for it.
    fn step(&self) -> Option<()> {
        self.work.charge(1);
        (!self.work.is_exceeded()).then_some(())
    }

    /// Whether a node is in the document still.
    pub(super) fn is_there(&self, id: NodeId) -> bool {
        let above = std::iter::successors(Some(id), |id| {
            self.step()?;
            self.node(*id).and_then(|node| node.parent)
        });
        above.last() == Some(DOCUMENT)
    }

    /// The element's lowercase name; empty for anything that is not an element.
    pub(super) fn tag(&self, id: NodeId) -> &str {
        match self.node(id).map(|node| &node.data) {
            Some(NodeData::Element { name, .. }) => &name.local,
            Some(NodeData::Document | NodeData::Text(_) | NodeData::Comment(_)) | None => "",
        }
    }

    /// Whether the element is a part of a drawing, or the drawing itself. HTML that a drawing holds is not.
    pub(super) fn is_of_drawing(&self, id: NodeId) -> bool {
        matches!(self.node(id).map(|node| &node.data), Some(NodeData::Element { name, .. }) if name.ns == ns!(svg))
    }

    /// The value of an attribute.
    pub(super) fn attribute(&self, id: NodeId, name: &str) -> Option<&str> {
        let value = self.uncharged_attribute(id, name);
        self.work.charge(1 + value.map_or(0, str::len));
        value
    }

    /// The value of an attribute, for callers that do not look at all of it, or not every time.
    pub(super) fn uncharged_attribute(&self, id: NodeId, name: &str) -> Option<&str> {
        match self.node(id).map(|node| &node.data) {
            Some(NodeData::Element { attributes, .. }) => attributes
                .iter()
                .find(|attribute| &*attribute.name.local == name)
                .map(|attribute| &*attribute.value),
            Some(NodeData::Document | NodeData::Text(_) | NodeData::Comment(_)) | None => None,
        }
    }

    /// The class names, or nothing if there are absurdly many.
    pub(super) fn class(&self, id: NodeId) -> &str {
        self.short_attribute(id, "class")
    }

    /// The inline CSS, or nothing if there is absurdly much.
    pub(super) fn style(&self, id: NodeId) -> &str {
        self.short_attribute(id, "style")
    }

    /// An attribute that is searched. The parser can repeat an element very often, so a long value
    /// would be expensive.
    fn short_attribute(&self, id: NodeId, name: &str) -> &str {
        let value = self
            .uncharged_attribute(id, name)
            .filter(|value| value.len() <= MAX_SEARCHED_BYTES)
            .unwrap_or_default();
        self.work.charge(1 + value.len());
        value
    }

    /// Whether the element is of any of these classes.
    pub(super) fn has_any_class(&self, id: NodeId, classes: &[&str]) -> bool {
        self.class(id)
            .split_ascii_whitespace()
            .any(|own| classes.contains(&own))
    }

    pub(super) fn has_class(&self, id: NodeId, class: &str) -> bool {
        self.has_any_class(id, &[class])
    }

    /// The node and everything below it, in document order.
    pub(super) fn subtree(&self, id: NodeId) -> impl Iterator<Item = NodeId> {
        self.subtree_pruned(id, |_| true)
    }

    /// Like [`Dom::subtree`], but without the descendants of nodes that `enter` turns down.
    pub(super) fn subtree_pruned(
        &self,
        id: NodeId,
        enter: impl Fn(NodeId) -> bool,
    ) -> impl Iterator<Item = NodeId> {
        std::iter::successors(Some(id), move |current| {
            self.step()?;
            let child = self
                .node(*current)
                .and_then(|node| node.first_child)
                .filter(|_| *current == id || enter(*current));
            child.or_else(|| self.after(*current, id))
        })
    }

    /// The next node in document order that is outside `current` but still inside `root`.
    fn after(&self, mut current: NodeId, root: NodeId) -> Option<NodeId> {
        while current != root {
            let node = self.node(current)?;
            if node.next.is_some() {
                return node.next;
            }
            current = node.parent?;
        }
        None
    }

    /// The text below a node, up to about `max_bytes`.
    pub(super) fn excerpt(&self, id: NodeId, max_bytes: usize) -> String {
        let mut text = String::new();
        for id in self.subtree(id) {
            if text.len() > max_bytes {
                break;
            }
            if let Some(NodeData::Text(piece)) = self.node(id).map(|node| &node.data) {
                self.work.charge(piece.len().min(max_bytes));
                text.extend(piece.chars().take(max_bytes));
            }
        }
        text
    }

    /// Whether there is nothing but whitespace below a node.
    pub(super) fn is_blank(&self, id: NodeId) -> bool {
        !self
            .subtree(id)
            .any(|id| match self.node(id).map(|node| &node.data) {
                Some(NodeData::Text(text)) => {
                    let visible = text.trim_start();
                    self.work.charge(1 + text.len() - visible.len());
                    !visible.is_empty()
                }
                Some(NodeData::Element { .. } | NodeData::Document | NodeData::Comment(_))
                | None => false,
            })
    }
}
