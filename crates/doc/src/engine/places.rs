//! Which part of a document each struct is in, found from the bytes of all of it.
//!
//! That takes as long as loading the document, so it is asked only for something that was deleted
//! before the document was loaded. [`Nodes`](super::nodes::Nodes) knows about everything else.

use std::collections::HashMap;

use super::clocks::Clocks;
use super::nodes::Parent;
use super::update::{Id, Place, Step, UpdateScan};

/// What a struct is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Position {
    pub(super) parent: Parent,
    /// Whether it is or was the value of an attribute of the parent, and not among its children.
    pub(super) is_attribute: bool,
}

const GONE: Position = Position {
    parent: Parent::Gone,
    is_attribute: false,
};

/// The position of every struct that a document has or ever had.
///
/// Neighbouring structs of one client are mostly in the same place, so what is kept is only where
/// that changes: the first clock of each stretch, and its position.
#[derive(Debug, Default)]
pub(super) struct Places {
    positions: HashMap<u64, Vec<(u64, Position)>>,
    clocks: Clocks,
}

impl Places {
    /// `None` for what has come since these were found.
    pub(super) fn find(&self, id: Id) -> Option<Position> {
        if !self.clocks.has(id) {
            return None;
        }
        let stretches = self.positions.get(&id.client)?;
        let after = stretches.partition_point(|(start, _)| *start <= id.clock);
        let (_, position) = stretches.get(after.checked_sub(1)?)?;
        Some(*position)
    }

    /// Finds the position of every struct. Each only says what it is next to or in, so this goes from
    /// one to the next until it comes to one that is known.
    pub(super) fn of_document(document: &UpdateScan<'_>) -> Self {
        let mut finder = Finder::new(document);
        let mut places = Self::default();
        for section in &document.sections {
            let mut stretches: Vec<(u64, Position)> = Vec::new();
            for (id, step) in section.steps() {
                let position = finder.position_of(id);
                if stretches.last().is_none_or(|(_, last)| *last != position) {
                    stretches.push((id.clock, position));
                }
                places.clocks.raise(id.client, id.clock + step.len);
            }
            places.positions.insert(section.client, stretches);
        }
        places
    }
}

struct Finder<'a> {
    /// The structs of each client with the clocks they begin at.
    steps: HashMap<u64, Vec<(Id, &'a Step<'a>)>>,
    found: HashMap<Id, Position>,
}

impl<'a> Finder<'a> {
    fn new(document: &'a UpdateScan<'a>) -> Self {
        let sections = document.sections.iter();
        Self {
            steps: sections.map(|s| (s.client, s.steps().collect())).collect(),
            found: HashMap::new(),
        }
    }

    fn position_of(&mut self, id: Id) -> Position {
        let mut way = Vec::new();
        let mut at = self.struct_at(id);
        let position = loop {
            let Some((id, step)) = at else { break GONE };
            if let Some(position) = self.found.get(&id) {
                break *position;
            }
            // Should it come back here, which no document does, it finds this.
            self.found.insert(id, GONE);
            way.push(id);
            let (parent, is_attribute) = match step.place {
                Place::Beside { left, right } => {
                    at = left.or(right).and_then(|next| self.struct_at(next));
                    continue;
                }
                Place::In(parent) => (Parent::Item(parent), false),
                Place::Attribute(parent) => (Parent::Item(parent), true),
                Place::Root => (Parent::Document, false),
                Place::Nowhere => break GONE,
            };
            break Position {
                parent,
                is_attribute,
            };
        };
        for id in way {
            self.found.insert(id, position);
        }
        position
    }

    /// The struct that this clock is in, with the clock that begins it.
    fn struct_at(&self, id: Id) -> Option<(Id, &'a Step<'a>)> {
        let steps = self.steps.get(&id.client)?;
        let after = steps.partition_point(|(start, _)| start.clock <= id.clock);
        steps.get(after.checked_sub(1)?).copied()
    }
}
