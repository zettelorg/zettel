//! The blocks of a page that nobody can write: this version of the server does not know what they are.

use std::collections::HashMap;

use zettel_api::{Block, BlockContent, BlockId};

use super::outline::own_ids;

/// A block of the page that nobody can write, which another block is.
#[derive(Clone, Copy)]
pub(super) struct Stays<'a> {
    /// The id by which the page knows it: none, if an earlier block has the same one.
    pub(super) id: Option<&'a BlockId>,
}

/// The blocks of a page that nobody can write. Each of them is that for one block only, since the page has it
/// once: whoever asks for a second one that reads the same asks for a new one.
pub(super) struct Unknown<'a> {
    /// By the id that is written on each, with what they read as.
    by_id: HashMap<&'a BlockId, Vec<(&'a BlockContent, Stays<'a>)>>,
    /// How many are left that read as this, under any id or none.
    alike: HashMap<&'a BlockContent, usize>,
}

impl<'a> Unknown<'a> {
    pub(super) fn on(have: &'a [Block]) -> Self {
        let mut unknown = Self {
            by_id: HashMap::new(),
            alike: HashMap::new(),
        };
        for (block, id) in have.iter().zip(own_ids(have)) {
            if !matches!(block.content, BlockContent::Unsupported { .. }) {
                continue;
            }
            *unknown.alike.entry(&block.content).or_default() += 1;
            if let Some(written) = &block.id {
                let same = unknown.by_id.entry(written).or_default();
                same.push((&block.content, Stays { id }));
            }
        }
        unknown
    }

    /// One fewer is left that reads as this. `None` if none was.
    fn take_one(&mut self, content: &BlockContent) -> Option<()> {
        let left = self.alike.get_mut(content).filter(|left| **left > 0)?;
        *left -= 1;
        Some(())
    }

    /// The block of the page that `block` is: one with its id that reads the same.
    pub(super) fn take(&mut self, block: &Block) -> Option<Stays<'a>> {
        let same = self.by_id.get(block.id.as_ref()?)?;
        let at = same
            .iter()
            .position(|(content, _)| *content == &block.content)?;
        self.take_one(&block.content)?;
        let same = self.by_id.get_mut(block.id.as_ref()?)?;
        Some(same.remove(at).1)
    }

    /// Sets aside each block that is left and has one of these ids, which wanted blocks have. Such a block is
    /// the wanted one with its id or none: [`replace`](super::replace()) gives it to no other one that reads the
    /// same.
    pub(super) fn set_aside<'b>(&mut self, wanted: impl Iterator<Item = &'b BlockId>) {
        for id in wanted {
            let Some(same) = self.by_id.get_mut(id) else {
                continue;
            };
            // The one that the page knows by this id: a later one with it counts as having none.
            let Some(at) = same.iter().position(|(_, stays)| stays.id == Some(id)) else {
                continue;
            };
            let (content, _) = same.remove(at);
            self.take_one(content);
        }
    }

    /// Whether the page has a block left that reads as this, whatever is written on it as its id.
    pub(super) fn take_alike(&mut self, content: &BlockContent) -> bool {
        self.take_one(content).is_some()
    }
}
