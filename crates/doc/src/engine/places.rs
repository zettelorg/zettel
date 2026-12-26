//! Which part of a document each struct is in.

use std::collections::HashMap;

use super::update::{Id, Place, Step, UpdateScan};

/// What something is directly in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Parent {
    Document,
    /// This element or text.
    Item(Id),
}

/// The parent of every struct that a document has or ever had.
///
/// Neighbouring structs of one client are mostly in the same place, so what is kept is only where
/// that changes: the first clock of each stretch, and its parent. That is `None` for what has been
/// collected as garbage.
#[derive(Debug, Default)]
pub(super) struct Places(HashMap<u64, Vec<(u64, Option<Parent>)>>);

impl Places {
    pub(super) fn parent_of(&self, id: Id) -> Option<Parent> {
        let stretches = self.0.get(&id.client)?;
        let after = stretches.partition_point(|(start, _)| *start <= id.clock);
        let (_, parent) = stretches.get(after.checked_sub(1)?)?;
        *parent
    }

    /// Notes the parent from `start` on, which is after everything noted for this client.
    pub(super) fn note(&mut self, start: Id, parent: Option<Parent>) {
        let stretches = self.0.entry(start.client).or_default();
        if stretches.last().is_none_or(|(_, last)| *last != parent) {
            stretches.push((start.clock, parent));
        }
    }

    pub(super) fn append(&mut self, newer: Self) {
        for (client, stretches) in newer.0 {
            for (clock, parent) in stretches {
                self.note(Id { client, clock }, parent);
            }
        }
    }

    /// Finds the parent of every struct in a whole document. Each only says what it is next to or
    /// in, so this goes from one to the next until it comes to one that is known.
    pub(super) fn of_document(document: &UpdateScan<'_>) -> Self {
        let mut finder = Finder::new(document);
        let mut places = Self::default();
        for section in &document.sections {
            for (id, _) in section.steps() {
                places.note(id, finder.parent_of(id));
            }
        }
        places
    }
}

struct Finder<'a> {
    /// The structs of each client with the clocks they begin at.
    steps: HashMap<u64, Vec<(Id, &'a Step<'a>)>>,
    found: HashMap<Id, Option<Parent>>,
}

impl<'a> Finder<'a> {
    fn new(document: &'a UpdateScan<'a>) -> Self {
        let sections = document.sections.iter();
        Self {
            steps: sections.map(|s| (s.client, s.steps().collect())).collect(),
            found: HashMap::new(),
        }
    }

    fn parent_of(&mut self, id: Id) -> Option<Parent> {
        let mut way = Vec::new();
        let mut at = self.struct_at(id);
        let parent = loop {
            let Some((id, step)) = at else { break None };
            if let Some(parent) = self.found.get(&id) {
                break *parent;
            }
            // Should it come back here, which no document does, it finds this.
            self.found.insert(id, None);
            way.push(id);
            match step.place {
                Place::Beside { left, right } => {
                    at = left.or(right).and_then(|next| self.struct_at(next));
                }
                Place::In(parent) | Place::Attribute(parent, _) => {
                    break Some(Parent::Item(parent));
                }
                Place::Root => break Some(Parent::Document),
                Place::Nowhere => break None,
            }
        };
        for id in way {
            self.found.insert(id, parent);
        }
        parent
    }

    /// The struct that this clock is in, with the clock that begins it.
    fn struct_at(&self, id: Id) -> Option<(Id, &'a Step<'a>)> {
        let steps = self.steps.get(&id.client)?;
        let after = steps.partition_point(|(start, _)| start.clock <= id.clock);
        steps.get(after.checked_sub(1)?).copied()
    }
}
