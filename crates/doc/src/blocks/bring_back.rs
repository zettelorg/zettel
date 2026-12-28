//! An older version of a page, for the page to have it again.

use std::collections::{BTreeSet, HashMap, HashSet};

use zettel_api::{Block, BlockContent, BlockId, Inline, Mark, MarkdownLoss};

use super::lines::lines_mut;
use super::outline::{canonical, own_ids};
use super::write::{Threads, threads};

/// Makes of an older version what can be written on the page that has the blocks `have`, and says what is lost.
///
/// All that a version says can be read, but some of it only the document of the page had, and not its blocks. So a
/// comment is left out unless the page still has it. A block that this version of the server does not know stays if it is
/// still on the page as it was, under the same id. Otherwise its text becomes a paragraph.
///
/// A version can have an id twice, as a page can after a merge. A block that stays is the one of the page, so it has
/// the id by which the page knows it, and no other block of the version has that id then. That is how
/// [`replace`](super::replace()) finds each of them again. It still refuses one that has to move and has content in it
/// that no editor writes, of which the blocks say nothing.
#[must_use]
pub fn bring_back(have: &[Block], older: Vec<Block>) -> (Vec<Block>, BTreeSet<MarkdownLoss>) {
    let mut unknown = Unknown::on(have);
    let stays: Vec<Option<Stays<'_>>> = older.iter().map(|block| unknown.take(block)).collect();
    let taken: HashSet<&BlockId> = stays
        .iter()
        .flatten()
        .filter_map(|stays| stays.id)
        .collect();
    let there = There {
        threads: threads(have),
        taken,
    };
    let mut lost = BTreeSet::new();
    let block = |(block, stays): (Block, Option<Stays<'_>>)| match stays {
        Some(Stays { id }) => Block {
            id: id.cloned(),
            ..block
        },
        None => there.readable(block, &mut lost),
    };
    let blocks: Vec<Block> = older.into_iter().zip(stays).map(block).collect();
    // The text of an unknown block can have several lines.
    (canonical(&blocks), lost)
}

/// A block of the page that nobody can write, which a block of the older version is.
#[derive(Clone, Copy)]
struct Stays<'a> {
    /// The id by which the page knows it: none, if an earlier block has the same one.
    id: Option<&'a BlockId>,
}

/// The blocks of the page that nobody can write, by the id that is written on each, with what they read as.
struct Unknown<'a>(HashMap<&'a BlockId, Vec<(&'a BlockContent, Stays<'a>)>>);

impl<'a> Unknown<'a> {
    fn on(have: &'a [Block]) -> Self {
        let mut unknown: HashMap<_, Vec<_>> = HashMap::new();
        for (block, id) in have.iter().zip(own_ids(have)) {
            if let (Some(written), BlockContent::Unsupported { .. }) = (&block.id, &block.content) {
                let same = unknown.entry(written).or_default();
                same.push((&block.content, Stays { id }));
            }
        }
        Self(unknown)
    }

    /// The block of the page that `block` is: one with its id that reads the same. Each is that for one block only,
    /// since the page has it once.
    fn take(&mut self, block: &Block) -> Option<Stays<'a>> {
        let same = self.0.get_mut(block.id.as_ref()?)?;
        let at = same
            .iter()
            .position(|(content, _)| *content == &block.content)?;
        Some(same.remove(at).1)
    }
}

/// What the page has now, for the blocks of the older version that are written anew.
struct There<'a> {
    threads: Threads<'a>,
    /// The ids of the blocks that stay.
    taken: HashSet<&'a BlockId>,
}

impl There<'_> {
    /// A block with nothing that only the document of the page could have.
    fn readable(&self, mut block: Block, lost: &mut BTreeSet<MarkdownLoss>) -> Block {
        block.id = block.id.filter(|id| !self.taken.contains(id));
        if let BlockContent::Unsupported { text, .. } = block.content {
            lost.insert(MarkdownLoss::UnknownBlock);
            let marks = Vec::new();
            block.content = BlockContent::Paragraph {
                text: vec![Inline::Text { text, marks }],
            };
        }
        let lines = lines_mut(&mut block.content).into_iter().flatten();
        for inline in lines {
            if let Inline::Text { marks, .. } = inline {
                let before = marks.len();
                marks.retain(|mark| self.has(mark));
                if marks.len() < before {
                    lost.insert(MarkdownLoss::Comment);
                }
            }
        }
        block
    }

    fn has(&self, mark: &Mark) -> bool {
        match mark {
            Mark::Comment { thread_id } => self.threads.contains(thread_id),
            Mark::Bold
            | Mark::Italic
            | Mark::Underline
            | Mark::Strike
            | Mark::Code
            | Mark::Link { .. }
            | Mark::Color { .. } => true,
        }
    }
}
