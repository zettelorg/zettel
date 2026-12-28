//! Finds out whether everything an update builds on is there, and that it does not go too deep.

use super::clocks::Clocks;
use super::error::Refusal;
use super::nodes::{Node, NodeKind, Nodes, Parent};
use super::places::Places;
use super::update::{Attribute, Holds, Id, Place, Section, Step, UpdateScan, Worth};

/// What is known of the document, and how deep an element may be in it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Known<'a> {
    pub(super) clocks: &'a Clocks,
    /// What it had when it was loaded. What has come since is in `nodes`, or it is in a text.
    pub(super) loaded: &'a Clocks,
    pub(super) nodes: &'a Nodes,
    /// Where everything was that is not a node, if somebody had to find out.
    pub(super) places: Option<&'a Places>,
    pub(super) nesting: usize,
}

/// What the document has to be told once the update is in it.
#[derive(Debug, Default)]
pub(super) struct News {
    pub(super) clocks: Clocks,
    pub(super) nodes: Nodes,
}

/// Why an update does not go through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Stop {
    Refused(Refusal),
    /// An element is next to something that is not a node, or not any more. [`Places`] tells what
    /// that was.
    NeedsPlaces,
}

impl From<Refusal> for Stop {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal)
    }
}

/// Checks an update in which one client writes.
///
/// It may refer to what is in the document, and to what that client has written before. Everything
/// else would have to wait for another update, or for ever if two structs refer to each other.
pub(super) fn check(update: &UpdateScan<'_>, known: Known<'_>) -> Result<News, Stop> {
    let mut news = News::default();
    for section in &update.sections {
        let mut client = Client {
            known,
            reach: known.clocks.of(section.client),
            news: &mut news,
        };
        client.go_through(section)?;
        let reach = client.reach;
        news.clocks.raise(section.client, reach);
    }
    let reaches = |clocks: &Clocks, client, end| clocks.of(client) >= end;
    let is_there = update.deleted.iter().all(|range| {
        reaches(&news.clocks, range.client, range.end)
            || reaches(known.clocks, range.client, range.end)
    });
    if is_there {
        Ok(news)
    } else {
        Err(Refusal::WouldWait.into())
    }
}

/// Where a struct is, as far as it matters for what may be next to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spot {
    /// Among elements and texts.
    Among(Parent),
    InText,
    /// In this attribute of this element.
    InAttribute(Parent, Attribute),
    /// Next to or in something that was deleted before the document was loaded.
    Unclear,
}

struct Client<'a> {
    known: Known<'a>,
    /// The first clock of this client that is not there yet.
    reach: u64,
    news: &'a mut News,
}

impl Client<'_> {
    fn go_through(&mut self, section: &Section<'_>) -> Result<(), Stop> {
        for (id, step) in section.steps() {
            let end = id.clock + step.len;
            if step.holds == Holds::Gap || end <= self.reach {
                continue;
            }
            let has = |other: Id| {
                if other.client == id.client {
                    other.clock < id.clock
                } else {
                    self.known.clocks.has(other)
                }
            };
            let refers_to = references(step.place).into_iter().flatten();
            if id.clock > self.reach || !refers_to.into_iter().all(has) {
                return Err(Refusal::WouldWait.into());
            }
            let len = step.len;
            if let Some((kind, parent)) = self.new_node(step)? {
                self.news.nodes.add(id, Node { kind, parent, len });
            }
            self.reach = end;
        }
        Ok(())
    }

    fn node(&self, id: Id) -> Option<Node> {
        self.known.nodes.get(id).or_else(|| self.news.nodes.get(id))
    }

    /// What to remember of a struct. Checks that it is where it belongs: letters and marks in a
    /// text, values in an attribute, and everything else in an element or right in the document.
    fn new_node(&self, step: &Step<'_>) -> Result<Option<(NodeKind, Parent)>, Stop> {
        let spot = self.spot(step.place)?;
        match (step.holds, spot) {
            (Holds::Gap, _) => Ok(None),
            (Holds::Element, Spot::Among(parent)) => {
                self.check_nesting(parent)?;
                Ok(Some((NodeKind::Element, parent)))
            }
            (Holds::TextNode, Spot::Among(parent)) => Ok(Some((NodeKind::Text, parent))),
            (Holds::Element | Holds::TextNode, Spot::Unclear) => Err(Stop::NeedsPlaces),
            (Holds::Text(_) | Holds::Mark | Holds::Nothing, Spot::InText) => Ok(None),
            (Holds::Value(Worth::NoName), Spot::Unclear) => Err(Stop::NeedsPlaces),
            // It takes long to find out, and any letter can be next to one that was there before.
            (Holds::Text(_) | Holds::Mark | Holds::Value(_) | Holds::Nothing, Spot::Unclear) => {
                Ok(Some((NodeKind::Unclear, Parent::Gone)))
            }
            (Holds::Text(_) | Holds::Mark, Spot::Among(Parent::Gone)) => {
                Ok(Some((NodeKind::Deleted, Parent::Gone)))
            }
            (Holds::Value(Worth::NoName), Spot::InAttribute(_, Attribute::Name)) => {
                Err(NO_NAME.into())
            }
            (Holds::Value(_) | Holds::Nothing, Spot::InAttribute(parent, attribute)) => {
                Ok(Some((NodeKind::Value(attribute), parent)))
            }
            (Holds::Value(_), Spot::Among(Parent::Gone)) => {
                Ok(Some((NodeKind::Value(Attribute::Other), Parent::Gone)))
            }
            (Holds::Nothing, Spot::Among(parent)) => Ok(Some((NodeKind::Deleted, parent))),
            (Holds::Element | Holds::TextNode, Spot::InText | Spot::InAttribute(..))
            | (Holds::Text(_) | Holds::Mark, Spot::InAttribute(..) | Spot::Among(_))
            | (Holds::Value(_), Spot::InText | Spot::Among(_)) => Err(MISPLACED.into()),
        }
    }

    fn spot(&self, place: Place) -> Result<Spot, Refusal> {
        match place {
            Place::Root => Ok(Spot::Among(Parent::Document)),
            Place::Nowhere => Ok(Spot::Among(Parent::Gone)),
            Place::In(parent) => match self.kind_of_parent(parent)? {
                Some(NodeKind::Text) => Ok(Spot::InText),
                Some(_) => Ok(Spot::Among(Parent::Item(parent))),
                None => Ok(Spot::Among(Parent::Gone)),
            },
            Place::Attribute(parent, attribute) => match self.kind_of_parent(parent)? {
                Some(NodeKind::Text) => Err(MISPLACED),
                Some(_) | None => Ok(Spot::InAttribute(Parent::Item(parent), attribute)),
            },
            Place::Beside { left, right } => match (left.or(right), right.or(left)) {
                (Some(left), Some(right)) => self.between(left, right),
                (None, _) | (_, None) => Ok(Spot::Unclear),
            },
        }
    }

    /// `None` if it was deleted before the document was loaded, or before it came. Somebody else can
    /// have seen it all the same.
    fn kind_of_parent(&self, id: Id) -> Result<Option<NodeKind>, Refusal> {
        match self.node(id).map(|node| node.kind) {
            Some(kind @ (NodeKind::Element | NodeKind::Text)) => Ok(Some(kind)),
            Some(NodeKind::Deleted | NodeKind::Unclear) => Ok(None),
            Some(NodeKind::Value(_)) => Err(MISPLACED),
            None if self.known.loaded.has(id) => Ok(None),
            None => Err(MISPLACED),
        }
    }

    /// Neighbours are in the same place, or somebody made this up.
    fn between(&self, left: Id, right: Id) -> Result<Spot, Refusal> {
        match (self.spot_of(left), self.spot_of(right)) {
            (Spot::Among(Parent::Gone), spot) | (spot, Spot::Among(Parent::Gone)) => Ok(spot),
            (Spot::Unclear, Spot::Among(parent)) | (Spot::Among(parent), Spot::Unclear) => {
                Ok(Spot::Among(parent))
            }
            (Spot::Unclear, _) | (_, Spot::Unclear) => Ok(Spot::Unclear),
            (left, right) if left == right => Ok(left),
            _ => Err(MISPLACED),
        }
    }

    /// Where something is that is there.
    fn spot_of(&self, id: Id) -> Spot {
        let node = self.node(id);
        match node.map(|node| (node.kind, node.parent)) {
            Some((NodeKind::Element | NodeKind::Text | NodeKind::Deleted, parent)) => {
                return Spot::Among(parent);
            }
            Some((NodeKind::Value(attribute), parent)) => {
                return Spot::InAttribute(parent, attribute);
            }
            Some((NodeKind::Unclear, _)) => {}
            None if self.known.loaded.has(id) => {}
            None => return Spot::InText,
        }
        let Some(found) = self.known.places.and_then(|places| places.find(id)) else {
            return Spot::Unclear;
        };
        if let Some(attribute) = found.attribute {
            return Spot::InAttribute(found.parent, attribute);
        }
        let Parent::Item(parent) = found.parent else {
            return Spot::Among(found.parent);
        };
        match self.node(parent).map(|node| node.kind) {
            Some(NodeKind::Text) => Spot::InText,
            Some(NodeKind::Element) => Spot::Among(found.parent),
            // The parent itself was deleted before, so it can have been either.
            Some(NodeKind::Value(_) | NodeKind::Deleted | NodeKind::Unclear) | None => {
                Spot::Among(Parent::Gone)
            }
        }
    }

    /// Whether an element may be in this, which is in something else, and so on.
    fn check_nesting(&self, parent: Parent) -> Result<(), Refusal> {
        let max = self.known.nesting;
        let mut parent = Some(parent);
        for _ in 0..max {
            match parent {
                Some(Parent::Item(id)) => parent = self.node(id).map(|node| node.parent),
                Some(Parent::Document | Parent::Gone) | None => return Ok(()),
            }
        }
        Err(Refusal::NestedTooDeeply { max })
    }
}

const MISPLACED: Refusal =
    Refusal::Unsupported("anything but elements in elements and text in texts");

/// Browsers keep what they know of a block under its id. One that is something else could pass for
/// two of them, or for the one of another page.
const NO_NAME: Refusal = Refusal::Unsupported("an id that is not one");

fn references(place: Place) -> [Option<Id>; 2] {
    match place {
        Place::Beside { left, right } => [left, right],
        Place::In(parent) | Place::Attribute(parent, _) => [Some(parent), None],
        Place::Root | Place::Nowhere => [None, None],
    }
}

#[cfg(test)]
#[path = "order_tests.rs"]
mod tests;
