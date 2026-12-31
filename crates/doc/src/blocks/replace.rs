//! The changes that turn a page into another version of itself.

use std::ops::Range;

use zettel_api::{Block, BlockContent, BlockId, Indent};

use super::align::{Alignment, adopt_mention_ids, align};
use super::change_line::{Changes, MAX_STEPS, is_sound_code};
use super::change_table::NewRows;
use super::mentioned::adopt_moved_mentions;
use super::one_link::{OneLink, ShownAs};
use super::outline::canonical;
use super::read::{placed, stored_indent, stored_kind};
use super::sequence::Pair;
use super::write::{
    KnownThreads, ReadOnly, Threads, WriteError, node, node_name, own_attributes, threads,
};
use crate::engine::{AttrValue, Attributes, Edit, Element, Node, NodePath, Tree};
use crate::schema::{NodeKind, attribute, own_attribute_names};

/// The changes that make the page `current` read as `wanted`, to be made one after the other in
/// this order.
///
/// - A block that is the same is not touched, so nobody who edits it notices, and content that can
///   only be read stays. The one exception is a block of code with marks on its text, which only a
///   program can make: editors delete such a block, so the marks are taken off.
/// - A block with the same id is changed in place, and only where it is different: attribute by
///   attribute, cell by cell and word by word, so that whoever types in it at that moment keeps what
///   they type where they type it. It may have comments that the page has already, and no others.
/// - A block that moved is removed, and a copy of it is put in with what is different. One that this version does not know,
///   with content that no editor writes, cannot be copied: it stays, and the others move around it.
/// - A wanted block without an id, or with one that is not in the page, counts as the one with the same
///   content, if there is one.
/// - Very many changes in a very long page are one, which replaces everything from the first to the
///   last of them. What did not change in between is put in as a copy. Around blocks that cannot be copied it is one
///   for each stretch between two of them.
/// - An indent that is larger in the document than it is shown is left alone if it still shows the
///   same.
///
/// They are planned for exactly this tree. So the first is to be made at its
/// [`revision`](Tree::revision) and each of the others at the one that the engine has then, with
/// nothing else in between. Nobody should see only some of them.
///
/// # Errors
///
/// When a block that is new or has changed has content that can only be read, or two blocks that cannot be copied are wanted
/// in another order. Also when there are so many of these that no way around them is short enough.
pub fn replace(current: &Tree, wanted: &[Block]) -> Result<Vec<Edit>, WriteError> {
    replace_among(current, wanted, &KnownThreads::default())
}

/// The same for a page whose threads are `known`. A comment whose mark the page has stays as it is, whatever it
/// names. One that is new on its words is written if its thread is one of `known`, and refused otherwise: so a
/// thread that lost its words can be put back on them, and nobody writes the mark of a thread of another page, or
/// of none.
///
/// # Errors
///
/// As [`replace`].
pub fn replace_among(
    current: &Tree,
    wanted: &[Block],
    known: &KnownThreads,
) -> Result<Vec<Edit>, WriteError> {
    changes_to(current, wanted, known, (Unmovable::IsRefused, MAX_STEPS))
}

/// The same for an older version of the page, which [`bring_back`](super::bring_back()) has made of what can be written.
/// Two blocks that cannot be copied stay in the order that they have, whatever that of the version is: nobody could put
/// them into it, and to refuse would keep all of the version from coming back.
///
/// # Errors
///
/// As [`replace`], but not for that order.
pub fn put_back_among(
    current: &Tree,
    wanted: &[Block],
    known: &KnownThreads,
) -> Result<Vec<Edit>, WriteError> {
    changes_to(current, wanted, known, (Unmovable::Stays, MAX_STEPS))
}

/// What becomes of a block that cannot be copied and is wanted on the other side of another such block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unmovable {
    IsRefused,
    Stays,
}

/// `most`: the work that the changes may take the engine, while nobody can type ([`MAX_STEPS`]).
fn changes_to(
    current: &Tree,
    wanted: &[Block],
    known: &KnownThreads,
    (unmovable, most): (Unmovable, usize),
) -> Result<Vec<Edit>, WriteError> {
    let (places, have): (Vec<usize>, Vec<Block>) = placed(current).into_iter().unzip();
    // A merge can leave an id in a page twice. The second block with it counts as having none.
    let have = canonical(&have);
    let mut want = canonical(wanted);
    let elements: Vec<Option<&Element>> = places
        .iter()
        .map(|place| element(&current.children[*place]))
        .collect();
    let can_stay = |pair: Pair| can_become(elements[pair.have], &have[pair.have], &want[pair.want]);
    let is_fixed = |at: usize| cannot_be_copied(elements[at], &have[at]);
    let mut alignment = align(&have, &want, can_stay);
    if unmovable == Unmovable::Stays {
        let in_order = alignment.in_their_order(want.clone(), is_fixed);
        if in_order != want {
            want = canonical(&in_order);
            let can_stay =
                |pair: Pair| can_become(elements[pair.have], &have[pair.have], &want[pair.want]);
            alignment = align(&have, &want, can_stay);
        }
    }
    alignment.around(is_fixed);
    let Alignment { partner, stay } = alignment;
    for (want, partner) in want.iter_mut().zip(&partner) {
        if let Some(have) = partner.map(|partner| &have[partner]) {
            want.id = want.id.take().or_else(|| have.id.clone());
            adopt_mention_ids(&mut want.content, &have.content);
        }
    }
    adopt_moved_mentions(&mut want, &have);

    // What the page has stays, whatever it names. A thread that is stored can be named anew.
    let mut threads = threads(&have);
    threads.extend(known.set());
    let page = Page {
        nodes: &current.children,
        places,
        elements,
        have: &have,
        want,
        threads,
        partner,
        stay,
    };
    let Changes { edits, steps, .. } = page.changes()?;
    // The engine makes no other change next to content that no editor writes.
    if !edits.is_empty() && current.children.contains(&Node::Foreign) {
        let nodes = page.new_nodes(0..page.want.len())?;
        return Ok(vec![Edit::ReplaceAll { nodes }]);
    }
    if steps <= most {
        return Ok(edits);
    }
    let is_fixed = |pair: &&Pair| cannot_be_copied(page.elements[pair.have], &have[pair.have]);
    let fixed = page.stay.iter().filter(is_fixed);
    let fixed: Vec<Pair> = fixed.copied().collect();
    let Changes { edits, steps, .. } = page.rewrite(&fixed)?;
    match fixed.first() {
        Some(pair) if steps > most => {
            let name = node_name(&page.have[pair.have].content).to_owned();
            Err(ReadOnly::Unsupported { name }.at(pair.want))
        }
        Some(_) | None => Ok(edits),
    }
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
    have.content == want.content && is_sound(element)
        || !is_unsupported
            && node_name(&have.content) == node_name(&want.content)
            && (same_body(&have.content, &want.content) && is_sound(element)
                || !element.children.contains(&Node::Foreign))
}

/// Whether an editor accepts the node as it is. It would delete a block of code with marks in it, and all
/// of its text.
fn is_sound(element: &Element) -> bool {
    NodeKind::from_name(&element.name) != Some(NodeKind::CodeBlock) || is_sound_code(element)
}

/// Whether two blocks have the same children in the document, for nodes of the same name.
fn same_body(have: &BlockContent, want: &BlockContent) -> bool {
    if let (Some((_, have)), Some((_, want))) = (have.as_line(), want.as_line()) {
        return have == want;
    }
    match (have, want) {
        (
            BlockContent::Code { text: have, .. } | BlockContent::Html { text: have, .. },
            BlockContent::Code { text: want, .. } | BlockContent::Html { text: want, .. },
        ) => have == want,
        (BlockContent::Table { rows: have }, BlockContent::Table { rows: want }) => have == want,
        // All that is left has no children.
        (_, _) => true,
    }
}

impl Changes<'_> {
    /// Changes the children of a node where they are different.
    fn body(
        &mut self,
        path: &NodePath,
        element: &Element,
        have: &BlockContent,
        want: &BlockContent,
    ) -> Result<(), ReadOnly> {
        if let Some((_, line)) = want.as_line() {
            return self.line(path, element, line);
        }
        match (have, want) {
            (BlockContent::Table { rows: have }, BlockContent::Table { rows: want }) => {
                self.table(path, element, have, want)
            }
            (_, BlockContent::Code { text, .. } | BlockContent::Html { text, .. }) => {
                self.code(path, element, text)
            }
            (_, _) => Ok(()),
        }
    }
}

struct Page<'a> {
    nodes: &'a [Node],
    /// The index of each block's node.
    places: Vec<usize>,
    elements: Vec<Option<&'a Element>>,
    have: &'a [Block],
    want: Vec<Block>,
    threads: Threads<'a>,
    /// For each wanted block, the one there is.
    partner: Vec<Option<usize>>,
    /// The blocks that stay in their place.
    stay: Vec<Pair>,
}

impl Page<'_> {
    /// From the bottom to the top, so that no change moves what the next ones are about.
    fn changes(&self) -> Result<Changes<'_>, WriteError> {
        let mut changes = Changes::new(&self.threads, self.nodes.len());
        let mut below = Pair {
            have: self.have.len(),
            want: self.want.len(),
        };
        for pair in self.stay.iter().rev() {
            self.replace_between(Some(*pair), below, &mut changes)?;
            self.change(*pair, &mut changes)?;
            below = *pair;
        }
        self.replace_between(None, below, &mut changes)?;
        Ok(changes)
    }

    /// Everything between two blocks that stay.
    fn replace_between(
        &self,
        above: Option<Pair>,
        below: Pair,
        changes: &mut Changes<'_>,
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
        changes.push(Edit::Replace {
            parent: NodePath::ROOT,
            range: start..end,
            nodes: self.new_nodes(from.want..below.want)?,
        });
        Ok(())
    }

    /// One change for each stretch between two blocks that are `fixed`, which stay as they are. Without any it is one
    /// that covers all.
    fn rewrite(&self, fixed: &[Pair]) -> Result<Changes<'_>, WriteError> {
        let mut changes = Changes::new(&self.threads, self.nodes.len());
        let mut below = Pair {
            have: self.have.len(),
            want: self.want.len(),
        };
        let mut stay = self.stay.as_slice();
        for pair in fixed.iter().rev() {
            let at = stay.partition_point(|other| other.have < pair.have);
            let (above, between) = stay.split_at(at);
            let between = between.get(1..).unwrap_or_default();
            self.rewrite_between(Some(*pair), (below, between), &mut changes)?;
            self.change(*pair, &mut changes)?;
            (below, stay) = (*pair, above);
        }
        self.rewrite_between(None, (below, stay), &mut changes)?;
        Ok(changes)
    }

    /// Everything between two blocks, but for what is the same at both ends. `stay`: those between them that can stay.
    fn rewrite_between(
        &self,
        above: Option<Pair>,
        (below, stay): (Pair, &[Pair]),
        changes: &mut Changes<'_>,
    ) -> Result<(), WriteError> {
        let from = above.map_or(Pair { have: 0, want: 0 }, |above| Pair {
            have: above.have + 1,
            want: above.want + 1,
        });
        let is_untouched = |pair: &Pair, place: Pair| *pair == place && self.is_unchanged(*pair);
        let from_top = stay.iter().enumerate();
        let top = from_top
            .take_while(|(n, pair)| {
                let place = Pair {
                    have: from.have + n,
                    want: from.want + n,
                };
                is_untouched(pair, place)
            })
            .count();
        let from_bottom = stay.iter().skip(top).rev().enumerate();
        let bottom = from_bottom
            .take_while(|(n, pair)| {
                let place = Pair {
                    have: below.have - n - 1,
                    want: below.want - n - 1,
                };
                is_untouched(pair, place)
            })
            .count();
        let have = from.have + top..below.have - bottom;
        let want = from.want + top..below.want - bottom;
        if have.is_empty() && want.is_empty() {
            return Ok(());
        }
        let last = have.start.checked_sub(1);
        let start = last.map_or(0, |last| self.places[last] + 1);
        let end = self.places.get(have.end).copied();
        changes.push(Edit::Replace {
            parent: NodePath::ROOT,
            range: start..end.unwrap_or(self.nodes.len()),
            nodes: self.new_nodes(want)?,
        });
        Ok(())
    }

    /// Nodes for some of the wanted blocks.
    fn new_nodes(&self, blocks: Range<usize>) -> Result<Vec<Node>, WriteError> {
        blocks.map(|place| self.new_node(place)).collect()
    }

    /// A node for a wanted block: a copy, if there is one with the same content, so that nothing is
    /// lost that can only be read or that this version does not know.
    fn new_node(&self, place: usize) -> Result<Node, WriteError> {
        let want = &self.want[place];
        let Some(partner) = self.partner[place] else {
            return node(place, want, &self.threads);
        };
        let have = &self.have[partner];
        if have.content == want.content
            && let Some(element) = self.elements[partner]
            && is_sound(element)
            && !element.children.iter().any(has_foreign)
        {
            let mut copy = element.clone();
            let pair = Pair {
                have: partner,
                want: place,
            };
            if self.shown_indent(pair, element) != want.indent {
                let indent = indent_value(want.indent);
                copy.attributes.insert(attribute::INDENT.to_owned(), indent);
            }
            let id = want.id.clone().unwrap_or_else(BlockId::generate);
            copy.attributes
                .insert(attribute::ID.to_owned(), id.as_str().into());
            return Ok(copy.into());
        }
        let mut node = node(place, want, &self.threads)?;
        if let (BlockContent::Table { rows: have }, BlockContent::Table { rows: want }) =
            (&have.content, &want.content)
            && let (Node::Element(new), Some(table)) = (&mut node, self.elements[partner])
        {
            let rows = NewRows::for_table(table, have).nodes(want, &self.threads);
            new.children = rows.map_err(|read_only| read_only.at(place))?;
        }
        Ok(node)
    }

    fn is_unchanged(&self, pair: Pair) -> bool {
        let is_shown_right = self.elements[pair.have]
            .is_none_or(|element| self.shown_indent(pair, element) == self.want[pair.want].indent);
        let has_id = self.have[pair.have].id == self.want[pair.want].id;
        let is_sound = self.elements[pair.have].is_none_or(is_sound);
        is_shown_right
            && has_id
            && is_sound
            && self.have[pair.have].content == self.want[pair.want].content
    }

    /// What is different about a block that stays.
    fn change(&self, pair: Pair, changes: &mut Changes<'_>) -> Result<(), WriteError> {
        let (have, want) = (&self.have[pair.have], &self.want[pair.want]);
        let Some(element) = self.elements[pair.have] else {
            return Ok(());
        };
        let path = NodePath::from([self.places[pair.have]]);
        let mut set = |name: &str, value: AttrValue| {
            changes.push(Edit::SetAttribute {
                element: path.clone(),
                name: name.to_owned(),
                value,
            });
        };
        if want.id != have.id
            && let Some(id) = &want.id
        {
            set(attribute::ID, id.as_str().into());
        }
        if self.shown_indent(pair, element) != want.indent {
            set(attribute::INDENT, indent_value(want.indent));
        }
        let is_sound = is_sound(element);
        if have.content == want.content && is_sound {
            return Ok(());
        }
        for (name, value) in changed_attributes(element, &have.content, &want.content) {
            set(name, value);
        }
        if !is_sound || !same_body(&have.content, &want.content) {
            let changed = changes.body(&path, element, &have.content, &want.content);
            changed.map_err(|read_only| read_only.at(pair.want))?;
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

/// Whether nobody can put this block anywhere else: this version does not know what it is, so it is not written anew, and
/// has content that the engine does not write.
fn cannot_be_copied(element: Option<&Element>, block: &Block) -> bool {
    matches!(block.content, BlockContent::Unsupported { .. })
        && element.is_some_and(|element| element.children.iter().any(has_foreign))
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
    // A kind that shows a link reads as a paragraph while its line is more than that link, and would show the
    // link again as soon as the line is no more than it. So what is written over such a line says its kind.
    let shows = stored_kind(&element.attributes).and_then(ShownAs::of_kind);
    let is_asleep = shows.is_some() && OneLink::shown(have).is_none();
    let change = |name: &'static str| {
        let new = value(&wanted, name);
        let is_right =
            same_kind && value(&read, name) == new && !(is_asleep && name == attribute::KIND);
        (!is_right && value(&element.attributes, name) != new).then_some((name, new))
    };
    let names = NodeKind::from_name(&element.name).map(own_attribute_names);
    names.into_iter().flatten().filter_map(change).collect()
}

#[cfg(test)]
#[path = "replace_tests.rs"]
mod tests;
