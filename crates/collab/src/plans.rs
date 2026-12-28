//! What programs do to a page that people have open.
//!
//! Both plans are made for the content at that very moment, on the document that everything goes through. So
//! what anybody types at the same time is either in it already or comes after it, and nothing is in between.

use std::collections::HashSet;

use zettel_api::{Block, BlockId, BodyPoint, WIRE_LIMITS};
use zettel_doc::blocks::{WriteError, held, read, replace, write};
use zettel_doc::engine::{Edit, NodePath, Tree};

use crate::{EditRefused, Plan};

/// What a room has found out about a plan, beside what it answers. It is said before the answer, and not at all
/// if the plan was never made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Planned {
    /// The edits are made, and wait to be stored.
    Made,
    /// A block of it can only be read. The answer is [`EditRefused::Changed`] then.
    Unwritable(WriteError),
}

impl Plan {
    /// Adds blocks at the end, whatever is there. One with an id that the page has already gets another.
    #[must_use]
    pub fn append(blocks: Vec<Block>, tell: impl FnOnce(Planned) + Send + 'static) -> Self {
        Self::new(held(&blocks), move |tree, _| {
            let have = tree.children.len();
            check_blocks(have, have + blocks.len())?;
            told(at_the_end(tree, blocks), tell)
        })
    }

    /// Makes `wanted` all there is, if `read` is still the last version, and nothing waits to be stored. Then
    /// whoever has read that version knows all that goes. What did not change is left alone.
    #[must_use]
    pub fn replace(
        read: BodyPoint,
        wanted: Vec<Block>,
        tell: impl FnOnce(Planned) + Send + 'static,
    ) -> Self {
        Self::new(held(&wanted), move |tree, now| {
            if now != Some(read) {
                return Err(EditRefused::Changed);
            }
            check_blocks(tree.children.len(), wanted.len())?;
            told(replace(tree, &wanted), tell)
        })
    }
}

/// Whether a page that has `have` blocks may have `wanted` of them. One that has too many, from before there was a
/// limit, can still be changed and made smaller.
///
/// # Errors
///
/// [`EditRefused::TooManyBlocks`].
pub fn check_blocks(have: usize, wanted: usize) -> Result<(), EditRefused> {
    let max = WIRE_LIMITS.page_blocks;
    if wanted > max && wanted > have {
        return Err(EditRefused::TooManyBlocks { max });
    }
    Ok(())
}

fn told(
    edits: Result<Vec<Edit>, WriteError>,
    tell: impl FnOnce(Planned),
) -> Result<Vec<Edit>, EditRefused> {
    match edits {
        Ok(edits) => {
            tell(Planned::Made);
            Ok(edits)
        }
        Err(error) => {
            tell(Planned::Unwritable(error));
            Err(EditRefused::Changed)
        }
    }
}

/// One edit, so that it is there as a whole or not at all, whoever has to undo it.
fn at_the_end(tree: &Tree, mut blocks: Vec<Block>) -> Result<Vec<Edit>, WriteError> {
    // It takes long to read a large page, and those who type on it wait meanwhile.
    if blocks.iter().any(|block| block.id.is_some()) {
        let there = read(tree);
        let there: HashSet<&BlockId> = there.iter().filter_map(|it| it.id.as_ref()).collect();
        for block in &mut blocks {
            block.id = block.id.take().filter(|id| !there.contains(id));
        }
    }
    let nodes = write(&blocks)?;
    let edit = Edit::Insert {
        parent: NodePath::ROOT,
        index: tree.children.len(),
        nodes,
    };
    Ok(if blocks.is_empty() {
        Vec::new()
    } else {
        vec![edit]
    })
}
