//! Finds out whether everything an update builds on is there, and that it does not go too deep.

use super::clocks::Clocks;
use super::error::Refusal;
use super::places::{Parent, Places};
use super::update::{Holds, Id, Place, Section, UpdateScan};

/// What is known of the document, and how deep an element may be in it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Known<'a> {
    pub(super) clocks: &'a Clocks,
    /// `None` when nobody has asked for them yet.
    pub(super) places: Option<&'a Places>,
    pub(super) nesting: usize,
}

/// What the document has to be told once the update is in it.
#[derive(Debug, Default)]
pub(super) struct News {
    pub(super) clocks: Clocks,
    pub(super) places: Places,
}

/// Checks an update in which one client writes.
///
/// It may refer to what is in the document, and to what that client has written before. Everything
/// else would have to wait for another update, or for ever if two structs refer to each other.
pub(super) fn check(update: &UpdateScan<'_>, known: Known<'_>) -> Result<News, Refusal> {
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
        Err(Refusal::WouldWait)
    }
}

struct Client<'a> {
    known: Known<'a>,
    /// The first clock of this client that is not there yet.
    reach: u64,
    news: &'a mut News,
}

impl Client<'_> {
    fn go_through(&mut self, section: &Section<'_>) -> Result<(), Refusal> {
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
                return Err(Refusal::WouldWait);
            }
            if self.known.places.is_some() {
                let is_element = matches!(step.holds, Holds::Element(_));
                self.note_place(id.client, step.place, is_element)?;
            }
            self.reach = end;
        }
        Ok(())
    }

    fn note_place(
        &mut self,
        client: u64,
        place: Place<'_>,
        is_element: bool,
    ) -> Result<(), Refusal> {
        // Two neighbours are in the same parent, unless somebody made this up.
        let parents = match place {
            Place::Root => [Some(Parent::Document), None],
            Place::In(parent) | Place::Attribute(parent, _) => [Some(Parent::Item(parent)), None],
            Place::Beside { left, right } => {
                [left, right].map(|id| id.and_then(|id| self.parent_of(id, client)))
            }
            Place::Nowhere => [None, None],
        };
        if is_element {
            for parent in parents.into_iter().flatten() {
                self.check_nesting(parent, client)?;
            }
        }
        let clock = self.reach;
        let [first, second] = parents;
        self.news
            .places
            .note(Id { client, clock }, first.or(second));
        Ok(())
    }

    /// Whether an element may be in this, which is in something else, and so on.
    fn check_nesting(&self, parent: Parent, client: u64) -> Result<(), Refusal> {
        let max = self.known.nesting;
        let mut parent = Some(parent);
        for _ in 0..max {
            match parent {
                Some(Parent::Item(id)) => parent = self.parent_of(id, client),
                Some(Parent::Document) | None => return Ok(()),
            }
        }
        Err(Refusal::NestedTooDeeply { max })
    }

    fn parent_of(&self, id: Id, client: u64) -> Option<Parent> {
        if id.client == client && !self.known.clocks.has(id) {
            self.news.places.parent_of(id)
        } else {
            self.known.places.and_then(|places| places.parent_of(id))
        }
    }
}

fn references(place: Place<'_>) -> [Option<Id>; 2] {
    match place {
        Place::Beside { left, right } => [left, right],
        Place::In(parent) | Place::Attribute(parent, _) => [Some(parent), None],
        Place::Root | Place::Nowhere => [None, None],
    }
}

#[cfg(test)]
#[path = "order_tests.rs"]
mod tests;
