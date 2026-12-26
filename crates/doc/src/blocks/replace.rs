//! The changes that turn a page into another version of itself.

use std::ops::Range;

use zettel_api::{Block, BlockContent, Indent};

use super::align::{Pair, adopt_mention_ids, align};
use super::outline::canonical;
use super::read::{placed, stored_indent};
use super::write::{WriteError, body, node, node_name, own_attributes};
use crate::engine::{AttrValue, Attributes, Edit, Element, Node, NodePath, Tree};
use crate::schema::{NodeKind, attribute, own_attribute_names};

/// For each change the engine goes over all blocks of the page. This many take it about half a second,
/// and nobody can type meanwhile.
const MAX_STEPS: usize = 10_000_000;

/// The changes that make the page `current` read as `wanted`, to be made one after the other in
/// this order.
///
/// - A block that is the same is not touched, so nobody who edits it notices, and content that can
///   only be read stays.
/// - A block with the same id is changed in place: its attributes one by one, and its text as a
///   whole. A block that moved is removed and put in again.
/// - A wanted block without an id counts as the one with the same content, if there is one.
/// - Very many changes in a very long page are one, which replaces everything from the first to the
///   last of them. What did not change in between is copied as it is.
/// - An indent that is larger in the document than it is shown is left alone if it still shows the
///   same.
///
/// They are planned for exactly this tree. So the first is to be made at its
/// [`revision`](Tree::revision) and each of the others at the one that the engine has then, with
/// nothing else in between. Nobody should see only some of them.
///
/// # Errors
///
/// When a block that is new or has changed has content that can only be read.
pub fn replace(current: &Tree, wanted: &[Block]) -> Result<Vec<Edit>, WriteError> {
    let (places, have): (Vec<usize>, Vec<Block>) = placed(current).into_iter().unzip();
    let mut want = canonical(wanted);
    // Even if a merge has left an id in it twice.
    if canonical(&have) == want {
        return Ok(Vec::new());
    }
    let elements: Vec<Option<&Element>> = places
        .iter()
        .map(|place| element(&current.children[*place]))
        .collect();
    let can_stay = |pair: Pair| can_become(elements[pair.have], &have[pair.have], &want[pair.want]);
    let pairs = align(&have, &want, can_stay);
    for pair in &pairs {
        let (have, want) = (&have[pair.have], &mut want[pair.want]);
        want.id.clone_from(&have.id);
        adopt_mention_ids(&mut want.content, &have.content);
    }

    let page = Page {
        nodes: &current.children,
        places,
        elements,
        have,
        want,
        pairs,
    };
    let edits = page.edits()?;
    // The engine makes no other change next to content that no editor writes.
    if !edits.is_empty() && current.children.contains(&Node::Foreign) {
        let nodes = page.copy(0..page.want.len())?;
        return Ok(vec![Edit::ReplaceAll { nodes }]);
    }
    if edits.len().saturating_mul(current.children.len()) > MAX_STEPS {
        return Ok(vec![page.rewrite()?]);
    }
    Ok(edits)
}

fn element(node: &Node) -> Option<&Element> {
    match node {
        Node::Element(element) => Some(element),
        Node::Text(_) | Node::Foreign => None,
    }
}

/// Whether the node of `have` can be changed into `want`.
fn can_become(element: Option<&Element>, have: &Block, want: &Block) -> bool {
    let Some(element) = element else {
        // Text without a block around it, which has no attributes to change.
        return have.content == want.content && want.indent == Indent::MIN;
    };
    let is_unsupported = matches!(have.content, BlockContent::Unsupported { .. });
    have.content == want.content
        || !is_unsupported
            && node_name(&have.content) == node_name(&want.content)
            && (same_body(&have.content, &want.content)
                || !element.children.contains(&Node::Foreign))
}

/// Whether two blocks have the same children in the document, for nodes of the same name.
fn same_body(have: &BlockContent, want: &BlockContent) -> bool {
    if let (Some((_, have)), Some((_, want))) = (have.as_line(), want.as_line()) {
        return have == want;
    }
    match (have, want) {
        (BlockContent::Code { text: have, .. }, BlockContent::Code { text: want, .. }) => {
            have == want
        }
        (BlockContent::Table { rows: have }, BlockContent::Table { rows: want }) => have == want,
        // All that is left has no children.
        (_, _) => true,
    }
}

struct Page<'a> {
    nodes: &'a [Node],
    /// The index of each block's node.
    places: Vec<usize>,
    elements: Vec<Option<&'a Element>>,
    have: Vec<Block>,
    want: Vec<Block>,
    /// The blocks that stay.
    pairs: Vec<Pair>,
}

impl Page<'_> {
    /// From the bottom to the top, so that no change moves what the next ones are about.
    fn edits(&self) -> Result<Vec<Edit>, WriteError> {
        let mut edits = Vec::new();
        let mut below = Pair {
            have: self.have.len(),
            want: self.want.len(),
        };
        for pair in self.pairs.iter().rev() {
            self.replace_between(Some(*pair), below, &mut edits)?;
            self.change(*pair, &mut edits)?;
            below = *pair;
        }
        self.replace_between(None, below, &mut edits)?;
        Ok(edits)
    }

    /// Everything between two blocks that stay.
    fn replace_between(
        &self,
        above: Option<Pair>,
        below: Pair,
        edits: &mut Vec<Edit>,
    ) -> Result<(), WriteError> {
        let from = above.map_or(Pair { have: 0, want: 0 }, |above| Pair {
            have: above.have + 1,
            want: above.want + 1,
        });
        if from == below {
            return Ok(());
        }
        let start = above.map_or(0, |above| self.places[above.have] + 1);
        let end = self
            .places
            .get(below.have)
            .copied()
            .unwrap_or(self.nodes.len());
        edits.push(Edit::Replace {
            parent: NodePath::ROOT,
            range: start..end,
            nodes: (from.want..below.want)
                .map(|place| node(place, &self.want[place]))
                .collect::<Result<_, _>>()?,
        });
        Ok(())
    }

    /// One change that covers all.
    fn rewrite(&self) -> Result<Edit, WriteError> {
        let (have, want) = (self.have.len(), self.want.len());
        let is_untouched = |pair: &Pair, place: Pair| *pair == place && self.is_unchanged(*pair);
        let from_top = self.pairs.iter().enumerate();
        let top = from_top
            .take_while(|(n, pair)| is_untouched(pair, Pair { have: *n, want: *n }))
            .count();
        let from_bottom = self.pairs.iter().skip(top).rev().enumerate();
        let bottom = from_bottom
            .take_while(|(n, pair)| {
                let place = Pair {
                    have: have - n - 1,
                    want: want - n - 1,
                };
                is_untouched(pair, place)
            })
            .count();
        let start = top.checked_sub(1).map_or(0, |last| self.places[last] + 1);
        let end = self.places.get(have - bottom).copied();
        Ok(Edit::Replace {
            parent: NodePath::ROOT,
            range: start..end.unwrap_or(self.nodes.len()),
            nodes: self.copy(top..want - bottom)?,
        })
    }

    /// The nodes of some of the wanted blocks. Those that did not change are the ones there are.
    fn copy(&self, blocks: Range<usize>) -> Result<Vec<Node>, WriteError> {
        let mut unchanged = vec![None; self.want.len()];
        for pair in self.pairs.iter().filter(|pair| self.is_unchanged(**pair)) {
            let node = &self.nodes[self.places[pair.have]];
            unchanged[pair.want] = Some(node).filter(|node| !has_foreign(node));
        }
        let copy = |place: usize| match unchanged[place] {
            Some(node) => Ok(node.clone()),
            None => node(place, &self.want[place]),
        };
        blocks.map(copy).collect()
    }

    fn is_unchanged(&self, pair: Pair) -> bool {
        let is_shown_right = self.elements[pair.have]
            .is_none_or(|element| self.shown_indent(pair, element) == self.want[pair.want].indent);
        is_shown_right && self.have[pair.have].content == self.want[pair.want].content
    }

    /// What is different about a block that stays.
    fn change(&self, pair: Pair, edits: &mut Vec<Edit>) -> Result<(), WriteError> {
        let (have, want) = (&self.have[pair.have], &self.want[pair.want]);
        let Some(element) = self.elements[pair.have] else {
            return Ok(());
        };
        let path = NodePath::from([self.places[pair.have]]);
        let mut set = |name: &str, value: AttrValue| {
            edits.push(Edit::SetAttribute {
                element: path.clone(),
                name: name.to_owned(),
                value,
            });
        };
        if self.shown_indent(pair, element) != want.indent {
            set(attribute::INDENT, indent_value(want.indent));
        }
        if have.content == want.content {
            return Ok(());
        }
        for (name, value) in changed_attributes(element, &have.content, &want.content) {
            set(name, value);
        }
        if !same_body(&have.content, &want.content) {
            let nodes = body(&want.content).map_err(|read_only| read_only.at(pair.want))?;
            edits.push(Edit::Replace {
                parent: path,
                range: 0..element.children.len(),
                nodes,
            });
        }
        Ok(())
    }

    /// How deep a block will be shown if its indent stays as it is in the document.
    fn shown_indent(&self, pair: Pair, element: &Element) -> Indent {
        let above = pair
            .want
            .checked_sub(1)
            .map(|above| self.want[above].indent);
        let deepest = above.map_or(0, |above| above.get() + 1);
        let stored = stored_indent(&element.attributes);
        Indent::try_from(deepest).map_or(stored, |deepest| stored.min(deepest))
    }
}

fn has_foreign(node: &Node) -> bool {
    match node {
        Node::Element(element) => element.children.iter().any(has_foreign),
        Node::Text(_) => false,
        Node::Foreign => true,
    }
}

fn indent_value(indent: Indent) -> AttrValue {
    match indent.get() {
        0 => AttrValue::Null,
        indent => i32::from(indent).into(),
    }
}

/// The attributes to set so that the content reads as wanted. One that reads right already is left
/// alone even if its value is unknown to this version.
fn changed_attributes(
    element: &Element,
    have: &BlockContent,
    want: &BlockContent,
) -> Vec<(&'static str, AttrValue)> {
    let value = |attributes: &Attributes, name: &str| {
        attributes.get(name).cloned().unwrap_or(AttrValue::Null)
    };
    let (read, wanted) = (own_attributes(have), own_attributes(want));
    // What the other attributes mean depends on the kind, so with another one they are compared
    // with what is in the document: a paragraph can have a `level` that nobody sees.
    let same_kind = value(&read, attribute::KIND) == value(&wanted, attribute::KIND);
    let change = |name: &'static str| {
        let new = value(&wanted, name);
        let is_right = same_kind && value(&read, name) == new;
        (!is_right && value(&element.attributes, name) != new).then_some((name, new))
    };
    let names = NodeKind::from_name(&element.name).map(own_attribute_names);
    names.into_iter().flatten().filter_map(change).collect()
}
