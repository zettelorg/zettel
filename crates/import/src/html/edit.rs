//! Changing a document before it is converted.

use html5ever::{Attribute, LocalName, QualName, ns};

use super::dom::{Dom, Node, NodeData, NodeId};

fn named(tag: &str) -> QualName {
    QualName::new(None, ns!(html), LocalName::from(tag))
}

impl Dom {
    /// Takes a node out, with all that is in it.
    pub(super) fn cut_out(&mut self, id: NodeId) {
        let Some(node) = self.nodes.get_mut(id) else {
            return;
        };
        let (parent, previous, next) = (node.parent.take(), node.previous.take(), node.next.take());
        match previous.and_then(|it| self.nodes.get_mut(it)) {
            Some(previous) => previous.next = next,
            None => {
                if let Some(parent) = parent.and_then(|it| self.nodes.get_mut(it)) {
                    parent.first_child = next;
                }
            }
        }
        match next.and_then(|it| self.nodes.get_mut(it)) {
            Some(next) => next.previous = previous,
            None => {
                if let Some(parent) = parent.and_then(|it| self.nodes.get_mut(it)) {
                    parent.last_child = previous;
                }
            }
        }
    }

    /// Puts a node that is nowhere at the end of another one.
    pub(super) fn append(&mut self, parent: NodeId, child: NodeId) {
        let last = self.nodes.get(parent).and_then(|node| node.last_child);
        if let Some(node) = self.nodes.get_mut(child) {
            (node.parent, node.previous, node.next) = (Some(parent), last, None);
        }
        if let Some(last) = last.and_then(|it| self.nodes.get_mut(it)) {
            last.next = Some(child);
        }
        if let Some(parent) = self.nodes.get_mut(parent) {
            parent.last_child = Some(child);
            parent.first_child = parent.first_child.or(Some(child));
        }
    }

    /// Puts a node that is nowhere behind another one.
    pub(super) fn put_behind(&mut self, before: NodeId, child: NodeId) {
        let Some((parent, next)) = self.nodes.get(before).map(|it| (it.parent, it.next)) else {
            return;
        };
        if let Some(node) = self.nodes.get_mut(child) {
            (node.parent, node.previous, node.next) = (parent, Some(before), next);
        }
        if let Some(before) = self.nodes.get_mut(before) {
            before.next = Some(child);
        }
        match next.and_then(|it| self.nodes.get_mut(it)) {
            Some(next) => next.previous = Some(child),
            None => {
                if let Some(parent) = parent.and_then(|it| self.nodes.get_mut(it)) {
                    parent.last_child = Some(child);
                }
            }
        }
    }

    fn add(&mut self, data: NodeData) -> NodeId {
        self.work.charge(1);
        self.nodes.push(Node {
            data,
            depth: 0,
            parent: None,
            previous: None,
            next: None,
            first_child: None,
            last_child: None,
        });
        self.nodes.len() - 1
    }

    /// A new element, which is nowhere.
    pub(super) fn element(&mut self, tag: &str) -> NodeId {
        self.add(NodeData::Element {
            name: named(tag),
            attributes: Vec::new(),
        })
    }

    /// A new piece of text, which is nowhere.
    pub(super) fn words(&mut self, text: String) -> NodeId {
        self.work.charge(text.len());
        self.add(NodeData::Text(text))
    }

    pub(super) fn rename(&mut self, id: NodeId, tag: &str) {
        if let Some(NodeData::Element { name, .. }) =
            self.nodes.get_mut(id).map(|node| &mut node.data)
        {
            *name = named(tag);
        }
    }

    /// Gives an element an attribute, in the place of the one that it has.
    pub(super) fn set(&mut self, id: NodeId, name: &str, value: &str) {
        self.work.charge(1 + value.len());
        let Some(NodeData::Element { attributes, .. }) =
            self.nodes.get_mut(id).map(|node| &mut node.data)
        else {
            return;
        };
        attributes.retain(|attribute| &*attribute.name.local != name);
        attributes.push(Attribute {
            name: QualName::new(None, ns!(), LocalName::from(name)),
            value: value.into(),
        });
    }

    pub(super) fn unset(&mut self, id: NodeId, name: &str) {
        if let Some(NodeData::Element { attributes, .. }) =
            self.nodes.get_mut(id).map(|node| &mut node.data)
        {
            attributes.retain(|attribute| &*attribute.name.local != name);
        }
    }

    /// The children of a node, to change them one after the other.
    pub(super) fn all_children(&self, id: NodeId) -> Vec<NodeId> {
        let children: Vec<NodeId> = self.children(id).collect();
        self.work.charge(children.len());
        children
    }

    /// Takes out all that is in a node, and puts this text there.
    pub(super) fn say_only(&mut self, id: NodeId, text: String) {
        for child in self.all_children(id) {
            self.cut_out(child);
        }
        let words = self.words(text);
        self.append(id, words);
    }
}
