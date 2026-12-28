//! The elements and texts of a document, and what each is in.

use std::collections::BTreeMap;
use std::ops::Range;

use super::ranges::Ranges;
use super::update::{Attribute, Id};

/// What something is directly in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Parent {
    Document,
    /// This element or text.
    Item(Id),
    /// Something that has been collected as garbage, and so it is gone as well.
    Gone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NodeKind {
    Element,
    Text,
    /// The value of this attribute, or a former one.
    Value(Attribute),
    /// Something next to elements and texts that its author had deleted before sending it, or
    /// anything at all that came for a place that is gone.
    Deleted,
    /// Next to something of which nobody has found out where it is. Mostly these are letters.
    Unclear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Node {
    pub(super) kind: NodeKind,
    pub(super) parent: Parent,
    /// How many clocks it has. An element and a text have one.
    pub(super) len: u64,
}

/// Every element and text that was there when the document was loaded, and everything that has come
/// since but is not known to be in a text. What was deleted meanwhile stays, because something may
/// still arrive for it.
#[derive(Debug, Default)]
pub(super) struct Nodes(BTreeMap<Id, Node>);

impl Nodes {
    pub(super) fn get(&self, id: Id) -> Option<Node> {
        let (start, node) = self.0.range(..=id).next_back()?;
        let is_in_it = start.client == id.client && id.clock < start.clock + node.len;
        is_in_it.then_some(*node)
    }

    pub(super) fn add(&mut self, id: Id, node: Node) {
        // Somebody who types makes one of these after the other.
        let is_text = match node.kind {
            NodeKind::Deleted | NodeKind::Unclear => node.parent == Parent::Gone,
            NodeKind::Element | NodeKind::Text | NodeKind::Value(_) => false,
        };
        if is_text
            && let Some((first, last)) = self.0.range_mut(..id).next_back()
            && (last.kind, last.parent) == (node.kind, node.parent)
            && (first.client, first.clock + last.len) == (id.client, id.clock)
        {
            last.len += node.len;
        } else {
            self.0.insert(id, node);
        }
    }

    pub(super) fn append(&mut self, newer: Self) {
        for (id, node) in newer.0 {
            self.add(id, node);
        }
    }

    pub(super) fn ids(&self) -> impl Iterator<Item = Id> + '_ {
        self.0.keys().copied()
    }

    /// Those that have a clock in one of these ranges.
    pub(super) fn within<'a>(&'a self, ranges: &'a Ranges) -> impl Iterator<Item = Id> + 'a {
        let ranges = ranges.iter().flat_map(|(client, ranges)| {
            let id = |clock: u64| Id {
                client: *client,
                clock,
            };
            ranges
                .iter()
                .map(move |range| id(range.start)..id(range.end))
        });
        ranges.flat_map(|range: Range<Id>| self.0.range(range).map(|(id, _)| *id))
    }

    /// This node, the one that it is in, and so on up to the top.
    pub(super) fn upwards(&self, from: Id) -> impl Iterator<Item = Id> + '_ {
        std::iter::successors(Some(from), |id| match self.get(*id)?.parent {
            Parent::Item(parent) => Some(parent),
            Parent::Document | Parent::Gone => None,
        })
    }
}
