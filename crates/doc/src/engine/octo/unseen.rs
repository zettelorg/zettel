//! Reads the text that is about to die, from the document as it is before, and what stands in it where
//! an update writes.

use std::collections::HashSet;
use std::sync::Arc;

use y_octo::{Doc, TextInsert, Value, XMLElement, XMLFragment, XMLText};

use super::contained;
use super::convert::attribute_from_value;
use super::range::resolve;
use super::read::{id_of, own_id};
use crate::engine::anchor::{Anchor, AnchorTarget, Side};
use crate::engine::client::ClientId;
use crate::engine::graves::{Grave, Graves};
use crate::engine::looks::Look;
use crate::engine::nodes::{NodeKind, Nodes, Parent};
use crate::engine::ranges::{Ranges, has, of, within, without};
use crate::engine::unseen::{Between, Characters, Page, UnseenText};
use crate::engine::update::{ID, Id, utf16_len};

/// The document before an update is put in place.
pub(super) struct Before<'a>(pub(super) &'a Doc);

impl Page for Before<'_> {
    fn shows(&self, first: Id, last: Id, _: Look) -> Between {
        // In which text a side of something is, and how many letters that text shows up to there.
        // `None` for what the document does not have, or has in nothing that is left.
        let place = |thing: Id, side| {
            let Id { client, clock } = thing;
            let target = AnchorTarget::Item { client, clock };
            let found = resolve(self.0, &Anchor { target, side })?;
            Some((found.r#type, found.index))
        };
        // As many letters in front of the first as behind the last: neither is a letter that shows,
        // and nothing between them is.
        let ends = || Some((place(last, Side::Behind)?, place(first, Side::Ahead)?));
        match contained(ends) {
            Ok(Some((behind, ahead))) if behind == ahead => Between::NoLetter,
            Ok(Some(_) | None) | Err(_) => Between::Something,
        }
    }
}

/// The text that dies when everything in `named` is deleted, without what is in `named` itself, in
/// the order in which it reads. Notes in `graves` where all that was.
///
/// It looks into the blocks at the top of the document in which something dies that is more than
/// text. So most updates cost nothing.
pub(super) fn dying_text(
    root: &XMLFragment,
    named: &Ranges,
    nodes: &Nodes,
    graves: &mut Graves,
) -> Vec<UnseenText> {
    let mut blocks = blocks_to_look_into(named, nodes, graves);
    if blocks.is_empty() {
        return Vec::new();
    }
    let mut burial = Burial {
        named,
        graves,
        unseen: Vec::new(),
    };
    let mut before = None;
    for child in root.iter() {
        if blocks.is_empty() {
            break;
        }
        let id = id_of(&child);
        if id.is_some_and(|id| blocks.remove(&id)) {
            burial.look_into(&child, before.as_ref().and_then(name_of));
        }
        if !burial.is_named(id) {
            before = child.to_xml_element().or(before);
        }
    }
    burial.unseen
}

/// The children of the document in which an element or a text dies.
fn blocks_to_look_into(named: &Ranges, nodes: &Nodes, graves: &Graves) -> HashSet<Id> {
    let is_alive = |id: &Id| {
        let is_node = nodes.get(*id).is_some_and(|node| match node.kind {
            NodeKind::Element | NodeKind::Text => true,
            NodeKind::Value(_) | NodeKind::Deleted | NodeKind::Unclear => false,
        });
        is_node && graves.of(*id, nodes).is_none()
    };
    let dying = nodes.within(named).filter(is_alive);
    let top = |id: Id| {
        let top = nodes.upwards(id).last()?;
        let is_top = nodes.get(top)?.parent == Parent::Document;
        is_top.then_some(top)
    };
    dying.filter_map(top).collect()
}

fn name_of(block: &XMLElement) -> Option<String> {
    let name = attribute_from_value(&block.get_attribute(ID)?);
    name.as_text().map(str::to_owned)
}

struct Burial<'a> {
    named: &'a Ranges,
    graves: &'a mut Graves,
    unseen: Vec<UnseenText>,
}

impl Burial<'_> {
    /// Looks into a child of the document. `after` is the name of the block before it.
    fn look_into(&mut self, child: &Value, after: Option<String>) {
        if let Some(block) = child.to_xml_element() {
            self.go_through(&block, false, name_of(&block).as_ref(), after.as_ref());
        } else if let Some(text) = child.to_xml_text() {
            let grave = Grave {
                after,
                ..Grave::default()
            };
            self.bury_text(&text, &Arc::new(grave));
        }
    }

    fn go_through(
        &mut self,
        element: &XMLElement,
        is_dying: bool,
        block: Option<&String>,
        after: Option<&String>,
    ) {
        let id = element.id().map(own_id);
        let is_dying = is_dying || self.is_named(id);
        let grave = Arc::new(Grave {
            element: Some(element.tag_name()),
            block: block.cloned(),
            after: after.cloned(),
        });
        if let Some(id) = id.filter(|_| is_dying) {
            self.graves.bury(id, Arc::clone(&grave));
        }
        for child in element.iter() {
            if let Some(element) = child.to_xml_element() {
                self.go_through(&element, is_dying, block, after);
            } else if let Some(text) = child.to_xml_text()
                && (is_dying || self.is_named(text.id().map(own_id)))
            {
                self.bury_text(&text, &grave);
            }
        }
    }

    fn is_named(&self, id: Option<Id>) -> bool {
        id.is_some_and(|id| has(self.named, id))
    }

    fn bury_text(&mut self, text: &XMLText, grave: &Arc<Grave>) {
        let Some(node) = text.id().map(own_id) else {
            return;
        };
        self.graves.bury(node, Arc::clone(grave));
        let mut goes_on = false;
        // It fails for a text with something in it that is none, which only a crafted update makes.
        for run in text.identity_runs().unwrap_or_default() {
            let TextInsert::Text(text) = &run.insert else {
                goes_on = false;
                continue;
            };
            let first = own_id(run.id);
            self.graves.bury_letters(first, utf16_len(text), node);
            goes_on = self.add_unseen(first, text, grave, goes_on);
        }
    }

    /// Adds what is unseen of some characters. It belongs to the last piece if that `goes_on`.
    /// Returns whether the last piece still does.
    fn add_unseen(&mut self, first: Id, text: &str, grave: &Grave, mut goes_on: bool) -> bool {
        let Some(client) = ClientId::new(first.client) else {
            return false;
        };
        let characters = Characters::new(text, first.clock);
        let clocks = characters.clocks();
        let named = within(of(self.named, first.client), &clocks);
        let mut read = clocks.start;
        let end = clocks.end;
        for part in without(&[clocks], &named) {
            goes_on &= part.start == read;
            read = part.end;
            let text = characters.get(&part);
            match self.unseen.last_mut() {
                Some(last) if goes_on && last.client == client => last.push(part, &text),
                Some(_) | None => {
                    let mut piece = grave.text(client);
                    piece.push(part, &text);
                    self.unseen.push(piece);
                }
            }
            goes_on = true;
        }
        goes_on && read == end
    }
}
