//! Remembers where things were that have been deleted, for text that still arrives there.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use super::client::ClientId;
use super::clocks::Clocks;
use super::late::{Letters, Rows};
use super::nodes::Nodes;
use super::ranges::{Ranges, add, of, within, without};
use super::unseen::UnseenText;
use super::update::{Holds, Id, Place, Section, UpdateScan};

/// Where a text was. The names are those of [`UnseenText`].
#[derive(Debug, Default)]
pub(super) struct Grave {
    pub(super) element: Option<String>,
    pub(super) block: Option<String>,
    pub(super) after: Option<String>,
}

impl Grave {
    /// Text that was here.
    pub(super) fn text(&self, client: ClientId) -> UnseenText {
        UnseenText {
            client,
            clocks: Vec::new(),
            text: String::new(),
            element: self.element.clone(),
            block: self.block.clone(),
            after: self.after.clone(),
        }
    }
}

/// What was deleted since the document was loaded.
#[derive(Debug, Default)]
pub(super) struct Graves {
    nodes: BTreeMap<Id, Arc<Grave>>,
    /// Everything that somebody has deleted by name.
    named: Ranges,
    /// The letters that were in a text when it was deleted, with that text.
    letters: Stretches,
    /// Everything that was typed since the document was loaded, with the text that it is in. If
    /// that is not known, with the letter that it was typed next to.
    typed: Stretches,
}

impl Graves {
    /// What nobody has deleted by name before. Only that can be alive, so that it costs nothing to
    /// name the same again and again.
    pub(super) fn named_first(&mut self, named: &Ranges) -> Ranges {
        let mut new = Ranges::new();
        for (client, named) in named {
            let known = self.named.entry(*client).or_default();
            let first = add(known, named);
            if !first.is_empty() {
                new.insert(*client, first);
            }
        }
        new
    }

    pub(super) fn bury(&mut self, node: Id, grave: Arc<Grave>) {
        self.nodes.insert(node, grave);
    }

    pub(super) fn bury_letters(&mut self, first: Id, len: u64, text: Id) {
        self.letters.0.insert(first, (len, text));
    }

    /// Where this element or text was, if it is gone.
    pub(super) fn of(&self, node: Id, nodes: &Nodes) -> Option<&Grave> {
        let mut around = nodes.upwards(node);
        around
            .find_map(|id| self.nodes.get(&id))
            .map(|grave| &**grave)
    }

    /// Notes where an update puts letters. `clocks` is what the document had before.
    pub(super) fn follow(&mut self, update: &UpdateScan<'_>, clocks: &Clocks) {
        for (id, step) in update.sections.iter().flat_map(Section::steps) {
            let is_new = id.clock + step.len > clocks.of(id.client);
            let is_in_text = match step.holds {
                // Of what is deleted already nobody can tell, and something may be next to it.
                Holds::Text(_) | Holds::Mark | Holds::Nothing => true,
                Holds::Gap | Holds::Element | Holds::TextNode | Holds::Value(_) => false,
            };
            if !is_new || !is_in_text {
                continue;
            }
            let next_to = match step.place {
                Place::In(text) => text,
                Place::Beside {
                    left: Some(left), ..
                } => {
                    if self.typed.goes_on(left, id, step.len) {
                        continue;
                    }
                    left
                }
                Place::Beside {
                    left: None,
                    right: Some(right),
                } => right,
                Place::Beside {
                    left: None,
                    right: None,
                }
                | Place::Root
                | Place::Attribute(..)
                | Place::Nowhere => continue,
            };
            // So that nobody ever has to go far.
            let text = self.text_of(next_to);
            self.typed.0.insert(id, (step.len, text));
        }
    }

    /// The text that a letter is or was in, or else something in the same text.
    fn text_of(&self, letter: Id) -> Id {
        let buried = |id: Id| self.letters.get(id).map(|(_, text)| text);
        if let Some(text) = buried(letter) {
            return text;
        }
        let Some((stretch, near)) = self.typed.get(letter) else {
            return letter;
        };
        let beside = self.letters.0.range(stretch).next();
        let beside = beside.map(|(_, (_, text))| *text);
        beside.or_else(|| buried(near)).unwrap_or(near)
    }

    /// The text that an update has brought for places that are gone: a piece for each place, which reads
    /// as it was typed. `dead` is all that is not in the document any more, and `clocks` what the
    /// document had before.
    ///
    /// Call [`Graves::follow`] first.
    pub(super) fn text_that_came_too_late(
        &self,
        update: &UpdateScan<'_>,
        dead: &Ranges,
        clocks: &Clocks,
        nodes: &Nodes,
    ) -> Vec<UnseenText> {
        if dead.is_empty() {
            return Vec::new();
        }
        let named = update.deletions();
        let late = |client, clocks: &Range<u64>| {
            let dead = within(of(dead, client), clocks);
            without(&dead, &within(of(&named, client), clocks))
        };
        let letters = Letters::read(update, |id, len| {
            !late(id.client, &(id.clock..id.clock + len)).is_empty()
        });
        if letters.is_empty() {
            // Nearly always, and then nobody has to know how the rest reads.
            return Vec::new();
        }
        let rows = Rows::read(update, clocks);
        let pieces = rows.all().filter_map(|row| {
            let late = row.flat_map(|(client, clocks)| {
                let late = late(client, &clocks).into_iter();
                late.map(move |clocks| (client, clocks))
            });
            self.piece(late, &letters, nodes)
        });
        pieces.collect()
    }

    /// The text with these clocks, which reads in one go. `None` if there is nothing.
    fn piece(
        &self,
        clocks: impl Iterator<Item = (u64, Range<u64>)>,
        letters: &Letters,
        nodes: &Nodes,
    ) -> Option<UnseenText> {
        let mut clocks = clocks.peekable();
        let (client, clock) = clocks
            .peek()
            .map(|(client, clocks)| (*client, clocks.start))?;
        let mut piece = self.empty_piece(Id { client, clock }, nodes)?;
        for (client, clocks) in clocks {
            for (clocks, text) in letters.get(client, &clocks) {
                piece.push(clocks, &text);
            }
        }
        (!piece.text.is_empty()).then_some(piece)
    }

    /// An empty piece for text that begins with this letter.
    fn empty_piece(&self, first: Id, nodes: &Nodes) -> Option<UnseenText> {
        let grave = self.of(self.text_of(first), nodes);
        let client = ClientId::new(first.client)?;
        Some(grave.unwrap_or(&Grave::default()).text(client))
    }
}

/// Clocks that follow each other: from the first, how many, and where all of them are.
#[derive(Debug, Default)]
struct Stretches(BTreeMap<Id, (u64, Id)>);

impl Stretches {
    fn get(&self, id: Id) -> Option<(Range<Id>, Id)> {
        let (first, (len, place)) = self.0.range(..=id).next_back()?;
        let end = Id {
            clock: first.clock + len,
            ..*first
        };
        (id < end).then_some((*first..end, *place))
    }

    /// Adds `len` clocks from `id` to the stretch that they follow, if they do.
    fn goes_on(&mut self, left: Id, id: Id, len: u64) -> bool {
        let follows = left.client == id.client && left.clock + 1 == id.clock;
        let Some((first, (known, _))) = self.0.range_mut(..=left).next_back() else {
            return false;
        };
        let is_there = first.client == left.client && left.clock < first.clock + *known;
        if follows && is_there {
            *known = (id.clock + len - first.clock).max(*known);
        }
        follows && is_there
    }
}
