//! The first content of a new document.

use zettel_api::{Block, BlockContent, Inline};

use super::outline::canonical;
use super::write::{WriteError, node, threads, write};
use crate::engine::{
    ClientId, DocEngine, Edit, EditError, Fault, Node, OctoEngine, Snapshot, SnapshotError,
};
use crate::schema::engine_config;

/// Why a page could not be made.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SeedError {
    #[error(transparent)]
    Write(#[from] WriteError),
    /// Mostly because the blocks are too much for one document.
    #[error(transparent)]
    Edit(#[from] EditError),
    #[error(transparent)]
    Snapshot(#[from] SnapshotError),
    #[error(transparent)]
    Fault(#[from] Fault),
}

/// The snapshot of a new page with these blocks. They are written as [`write()`] does.
///
/// # Errors
///
/// When a block can only be read, or the page would be too large.
pub fn seed(blocks: &[Block]) -> Result<Snapshot, SeedError> {
    document_of(write(blocks)?)
}

/// The snapshot of a page that begins again with blocks that it has had, because its document is lost. All
/// that can be read of it comes back: comments stay where they were, and of what this version does not know
/// there is the text, which becomes a paragraph.
///
/// # Errors
///
/// When the page would be too large.
pub fn seed_again(blocks: &[Block]) -> Result<Snapshot, SeedError> {
    let blocks: Vec<Block> = blocks.iter().map(known).collect();
    seed_with_threads(&blocks)
}

/// The snapshot of a new page that begins with threads about its words: those that its blocks have the marks of. Whoever
/// calls this stores the threads with the page.
///
/// # Errors
///
/// As [`seed()`], but for a comment.
pub fn seed_with_threads(blocks: &[Block]) -> Result<Snapshot, SeedError> {
    let blocks = canonical(blocks);
    let threads = threads(&blocks);
    let nodes = blocks.iter().enumerate();
    let nodes = nodes.map(|(place, block)| node(place, block, &threads));
    document_of(nodes.collect::<Result<_, _>>()?)
}

fn document_of(nodes: Vec<Node>) -> Result<Snapshot, SeedError> {
    let mut page = OctoEngine::create(ClientId::random(), engine_config())?;
    page.edit(page.revision(), &Edit::ReplaceAll { nodes })?;
    Ok(page.encode_snapshot()?)
}

/// A block as this version can write it: of one that it does not know there is the text, as a paragraph.
#[must_use]
pub fn known(block: &Block) -> Block {
    let mut block = block.clone();
    if let BlockContent::Unsupported { text, .. } = &block.content {
        let mut line = Vec::new();
        for (index, text) in text.split('\n').enumerate() {
            line.extend((index > 0).then_some(Inline::LineBreak));
            let (text, marks) = (text.to_owned(), Vec::new());
            line.extend((!text.is_empty()).then_some(Inline::Text { text, marks }));
        }
        block.content = BlockContent::Paragraph { text: line };
    }
    block
}
