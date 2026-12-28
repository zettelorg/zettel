//! An older version of a page, for the page to have it again.

use std::collections::{BTreeSet, HashMap};

use zettel_api::{Block, BlockContent, BlockId, Inline, Mark, MarkdownLoss};

use super::lines::lines_mut;
use super::outline::canonical;
use super::write::{Threads, threads};

/// Makes of an older version what can be written on the page that has the blocks `have`, and says what is lost.
///
/// All that a version says can be read, but some of it only the document of the page had, and not its blocks. So a
/// comment is left out unless the page still has it. A block that this version of the server does not know stays if it is
/// still on the page as it was. Otherwise its text becomes a paragraph.
#[must_use]
pub fn bring_back(have: &[Block], older: Vec<Block>) -> (Vec<Block>, BTreeSet<MarkdownLoss>) {
    let there = There {
        threads: threads(have),
        unknown: have.iter().filter_map(unknown).collect(),
    };
    let mut lost = BTreeSet::new();
    let block = |block| there.block(block, &mut lost);
    let blocks: Vec<Block> = older.into_iter().map(block).collect();
    // The text of an unknown block can have several lines.
    (canonical(&blocks), lost)
}

/// What the page has now and nobody can write.
struct There<'a> {
    threads: Threads<'a>,
    unknown: HashMap<&'a BlockId, &'a BlockContent>,
}

fn unknown(block: &Block) -> Option<(&BlockId, &BlockContent)> {
    let is_unknown = matches!(block.content, BlockContent::Unsupported { .. });
    let id = block.id.as_ref().filter(|_| is_unknown)?;
    Some((id, &block.content))
}

impl There<'_> {
    fn block(&self, mut block: Block, lost: &mut BTreeSet<MarkdownLoss>) -> Block {
        if let Some(text) = self.text_of_unknown(&block) {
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

    /// The text of a block that nobody can write.
    fn text_of_unknown(&self, block: &Block) -> Option<String> {
        let BlockContent::Unsupported { text, .. } = &block.content else {
            return None;
        };
        let there = block.id.as_ref().and_then(|id| self.unknown.get(id));
        (there != Some(&&block.content)).then(|| text.clone())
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
