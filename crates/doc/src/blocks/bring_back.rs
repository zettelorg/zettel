//! An older version of a page, for the page to have it again.

use std::collections::{BTreeSet, HashSet};

use zettel_api::{Block, BlockContent, BlockId, Inline, Mark, MarkdownLoss};

use super::lines::lines_mut;
use super::outline::canonical;
use super::unknown::{Stays, Unknown};
use super::write::{KnownThreads, Threads};

/// Makes of an older version what can be written on the page that has the blocks `have`, and says what is lost.
///
/// All that a version says can be read, but some of it only the document of the page had, and not its blocks. A
/// comment is not part of a version: its mark comes back where the version has it if its thread is one of `known`,
/// also when no word of the page carries it now, and the mark of a thread that is not there any more is left out.
/// A block that this version of the server does not know stays if it is
/// still on the page as it was, under the same id. Otherwise its text becomes a paragraph.
///
/// A version can have an id twice, as a page can after a merge. A block that stays is the one of the page, so it has
/// the id by which the page knows it, and no other block of the version has that id then. That is how
/// [`put_back_among`](super::put_back_among()) finds each of them again. One that has content in it that no editor writes,
/// of which the blocks say nothing, stays where it is there.
#[must_use]
pub fn bring_back(
    have: &[Block],
    older: Vec<Block>,
    known: &KnownThreads,
) -> (Vec<Block>, BTreeSet<MarkdownLoss>) {
    let mut unknown = Unknown::on(have);
    let stays: Vec<Option<Stays<'_>>> = older.iter().map(|block| unknown.take(block)).collect();
    let taken: HashSet<&BlockId> = stays
        .iter()
        .flatten()
        .filter_map(|stays| stays.id)
        .collect();
    let there = There {
        threads: known.set(),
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
            | Mark::Math
            | Mark::Link { .. }
            | Mark::Color { .. } => true,
        }
    }
}
