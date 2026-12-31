//! What programs do to a page that people have open.
//!
//! Both plans are made for the content at that very moment, on the document that everything goes through. So
//! what anybody types at the same time is either in it already or comes after it, and nothing is in between.

use std::collections::HashSet;

use std::sync::Arc;

use zettel_api::{Block, BlockId, BodyPoint, Indent, ThreadId, WIRE_LIMITS};
use zettel_doc::blocks::{
    COMMENT_RANGE, KnownThreads, WriteError, comment_mark, held, put_back_among, read,
    replace_among, write_inside,
};
use zettel_doc::engine::{Beside, Edit, NodePath, TextRange, Tree};
use zettel_doc::markdown::Names;
use zettel_doc::words::{HeadingError, section};

use crate::batch::{EditMakes, ThreadMark};
use crate::{EditRefused, Plan, Receipt};

/// What a room has found out about a plan, beside what it answers. It is said before the answer, and not at all
/// if the plan was never made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Planned {
    /// The room has come to make the plan. Its answer says whether the edits were made and stored.
    Made,
    /// A block of it can only be read. The answer is [`EditRefused::Changed`] then.
    Unwritable(WriteError),
    /// The page has not the one heading that the text was to go under. The answer is [`EditRefused::Changed`] then.
    NoSection(HeadingError),
}

/// What makes blocks out of a page, whose threads these are.
type Changes = fn(&Tree, &[Block], &KnownThreads) -> Result<Vec<Edit>, WriteError>;

impl Plan {
    /// Puts the mark of a comment thread on the text between two places, wherever that text is by the time the
    /// room makes the plan, and changes nothing else: not a letter, not a block, and no other mark.
    ///
    /// It is one edit, in the server's own name ([`Plan::as_server`]), with the limits of
    /// [`COMMENT_RANGE`], and whoever asks chooses nothing of it but the two places. The room refuses it with
    /// the engine's [`EditRefusal`](zettel_doc::engine::EditRefusal) for a place that the page does not have,
    /// for a range without text that takes a mark, for more text than one thread may be about, and for words
    /// that have as many threads as words may have. `receipt` is stored with the mark, and says that it is the
    /// mark of `thread` ([`Receipt::makes`]): so the thread is marked exactly if that is stored. `tell` hears
    /// that the room has come to make the plan: a room that ends before that has stored nothing of it.
    ///
    /// `beside` is asked at that moment for the threads of the page that are there, or on their way to be:
    /// only their marks count as lying on the words already. The mark of no thread is nothing, and takes no
    /// room from this one.
    #[must_use]
    pub fn mark(
        thread: ThreadId,
        range: TextRange,
        beside: impl FnOnce() -> Vec<ThreadId> + Send + 'static,
        receipt: Receipt,
        tell: impl FnOnce(Planned) + Send + 'static,
    ) -> Self {
        let mark = comment_mark(thread);
        let receipt = Receipt {
            makes: Some(EditMakes::Mark(ThreadMark::of(thread))),
            ..receipt
        };
        let most = COMMENT_RANGE;
        let plan = Self::new(0, move |_, _| {
            let beside = beside().into_iter().map(|other| comment_mark(other).name);
            let beside = Beside::Only(beside.collect());
            tell(Planned::Made);
            Ok(vec![Edit::AddMark {
                range,
                mark,
                most,
                beside,
            }])
        });
        plan.as_server().with(Arc::new(receipt))
    }

    /// Takes the mark of a comment thread off all the text of the page, in the server's own name. A page that
    /// does not have it stays as it is.
    #[must_use]
    pub fn unmark(thread: ThreadId) -> Self {
        let name = comment_mark(thread).name;
        let range = TextRange::everything();
        let plan = Self::new(0, move |_, _| Ok(vec![Edit::RemoveMark { range, name }]));
        plan.as_server()
    }

    /// Adds blocks at the end, whatever is there. One with an id that the page has already gets another.
    #[must_use]
    pub fn append(blocks: Vec<Block>, tell: impl FnOnce(Planned) + Send + 'static) -> Self {
        Self::new(held(&blocks), move |tree, _| {
            let have = tree.children.len();
            check_blocks(have, have + blocks.len())?;
            told(inserted(tree, have, Indent::MIN, blocks), tell)
        })
    }

    /// Adds blocks under the heading that says `heading`, as the last thing before the next heading of the same or
    /// a higher level ([`section()`]). It is found on the page as it is at that moment, and nothing of the page is
    /// written anew. `names` are those that whoever asks can see.
    #[must_use]
    pub fn append_under(
        heading: String,
        names: Names,
        blocks: Vec<Block>,
        tell: impl FnOnce(Planned) + Send + 'static,
    ) -> Self {
        Self::new(held(&blocks) + heading.len(), move |tree, _| {
            let have = tree.children.len();
            check_blocks(have, have + blocks.len())?;
            match section(tree, &names, &heading) {
                Ok(section) => told(inserted(tree, section.end(), section.depth(), blocks), tell),
                Err(error) => {
                    tell(Planned::NoSection(error));
                    Err(EditRefused::Changed)
                }
            }
        })
    }

    /// Makes `wanted` all there is, if `read` is still the last version, and nothing waits to be stored. Then
    /// whoever has read that version knows all that goes. What did not change is left alone.
    ///
    /// `known` are the comment threads of the page. A comment that `wanted` has on words which do not carry it
    /// yet is written if its thread is one of them, and makes the plan unwritable otherwise.
    #[must_use]
    pub fn replace(
        read: BodyPoint,
        wanted: Vec<Block>,
        known: KnownThreads,
        tell: impl FnOnce(Planned) + Send + 'static,
    ) -> Self {
        Self::become_with(replace_among, read, (wanted, known), tell)
    }

    /// The same for an older version of the page, which is never refused for a block that this server does not know and
    /// that cannot be moved: such a block stays where it is ([`put_back_among`]).
    #[must_use]
    pub fn bring_back(
        read: BodyPoint,
        wanted: Vec<Block>,
        known: KnownThreads,
        tell: impl FnOnce(Planned) + Send + 'static,
    ) -> Self {
        Self::become_with(put_back_among, read, (wanted, known), tell).of_before()
    }

    fn become_with(
        edits: Changes,
        read: BodyPoint,
        (wanted, known): (Vec<Block>, KnownThreads),
        tell: impl FnOnce(Planned) + Send + 'static,
    ) -> Self {
        let plan = Self::new(held(&wanted), move |tree, _| {
            check_blocks(tree.children.len(), wanted.len())?;
            told(edits(tree, &wanted, &known), tell)
        });
        plan.only_on(read)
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

/// Blocks before the child at `index`, inside of what is `depth` deep there. One edit, so that it is there as a whole or not at all, whoever has to undo it.
fn inserted(
    tree: &Tree,
    index: usize,
    depth: Indent,
    mut blocks: Vec<Block>,
) -> Result<Vec<Edit>, WriteError> {
    // It takes long to read a large page, and those who type on it wait meanwhile.
    if blocks.iter().any(|block| block.id.is_some()) {
        let there = read(tree);
        let there: HashSet<&BlockId> = there.iter().filter_map(|it| it.id.as_ref()).collect();
        for block in &mut blocks {
            block.id = block.id.take().filter(|id| !there.contains(id));
        }
    }
    let nodes = write_inside(&blocks, depth)?;
    let edit = Edit::Insert {
        parent: NodePath::ROOT,
        index,
        nodes,
    };
    Ok(if blocks.is_empty() {
        Vec::new()
    } else {
        vec![edit]
    })
}
