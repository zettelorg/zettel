//! Changing a page through its Markdown.

use std::ops::Range;

use zettel_api::{Block, BlockContent, Indent, MarkdownLoss, TextExchange};

use super::merge::{add_losses_of_text, merge};
use super::pairs::{Origin, origins};
use super::parse::{MAX_BLOCKS, ParseError, Parsed, parse, parse_within};
use super::render::{RenderError, can_have_children, render};
use super::table::{Layout, has_header_row};
use super::{Losses, Names};
use crate::blocks::{ListNumbers, canonical};

/// What to do with the Markdown of a page.
#[derive(Debug, Clone, Copy)]
pub enum Rewrite<'a> {
    /// This is all of the new one.
    Whole(&'a str),
    /// These pieces of it are exchanged, all at once.
    Pieces(&'a [TextExchange]),
}

/// A page after its Markdown was changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rewritten {
    /// For [`replace`](crate::blocks::replace()). A block that was there before has the id it had, but
    /// for the second one with an id that a merge has left twice.
    pub blocks: Vec<Block>,
    /// What the new Markdown says and a page has no place for, and what the blocks that were changed
    /// or removed had that Markdown cannot say.
    pub lost: Losses,
}

/// Why a page was not changed. Pieces count from 1.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RewriteError {
    #[error("piece {piece} occurs {found} times in the page, it has to occur exactly once")]
    NotOnce { piece: usize, found: usize },
    #[error("pieces {piece} and {other} overlap")]
    Overlap { piece: usize, other: usize },
    /// Without knowing which block is which, a change could destroy others. It does not happen: every
    /// block is written as one.
    #[error("the Markdown of {blocks} blocks reads as {read}")]
    Unequal { blocks: usize, read: usize },
    #[error(transparent)]
    Parse(#[from] ParseError),
    /// The page has no Markdown to compare with.
    #[error(transparent)]
    Render(#[from] RenderError),
}

/// The page `current`, as [`read`](crate::blocks::read()) gives it, after its Markdown was changed.
///
/// `names` have to be the ones that the Markdown was written with if pieces of it are exchanged.
/// Otherwise they do not matter: the title in a link to a page is not read.
///
/// Markdown says less than a page has. So the new text is compared with that of the page, and
///
/// - a block that is the same stays as it was, with its colours, comments and merged cells, even if
///   nothing of it can be written in Markdown;
/// - a block that was changed keeps its id, and all that it has besides on the text before the first
///   and after the last difference;
/// - only the others are new.
///
/// Written back without a change, the Markdown of a page changes nothing in it.
///
/// # Errors
///
/// When a piece does not occur exactly once, or when the Markdown is too long.
pub fn rewrite(
    current: &[Block],
    names: &Names,
    wanted: Rewrite<'_>,
) -> Result<Rewritten, RewriteError> {
    let page = render(current, names)?.markdown;
    let plain = parse_within(&page, usize::MAX)?.blocks;
    let Parsed {
        blocks: new,
        mut lost,
    } = match wanted {
        Rewrite::Whole(markdown) => parse(markdown)?,
        Rewrite::Pieces(pieces) => {
            let max_blocks = plain.len() + MAX_BLOCKS;
            parse_within(&exchange(&page, pieces)?, max_blocks)?
        }
    };
    if new == plain {
        let blocks = current.to_vec();
        return Ok(Rewritten { blocks, lost });
    }

    let old = canonical(current);
    if old.len() != plain.len() {
        return Err(RewriteError::Unequal {
            blocks: old.len(),
            read: plain.len(),
        });
    }
    let can_change = |index: usize| !matches!(old[index].content, BlockContent::Unsupported { .. });
    let origins = origins(&plain, &new, can_change);
    let mut is_gone = vec![true; old.len()];
    let mut placer = Placer::new(&old);
    let mut blocks = Vec::with_capacity(new.len());
    for (new, origin) in new.iter().zip(origins) {
        let mut block = new.clone();
        let mut before = None;
        if let Origin::Same(index) | Origin::Changed(index) = origin {
            is_gone[index] = false;
            before = Some(index);
            block.id.clone_from(&old[index].id);
            block.content = match origin {
                Origin::Same(_) => old[index].content.clone(),
                Origin::Changed(_) | Origin::None => {
                    let (old, plain) = (&old[index].content, &plain[index].content);
                    merge(old, plain, &new.content, &mut lost)
                }
            };
        }
        placer.place(&mut block, new, before);
        blocks.push(block);
    }
    let gone = old.iter().zip(is_gone).filter(|(_, is_gone)| *is_gone);
    gone.for_each(|(block, _)| add_losses(&block.content, &mut lost));
    Ok(Rewritten { blocks, lost })
}

/// What Markdown cannot say about a block.
fn add_losses(content: &BlockContent, lost: &mut Losses) {
    add_losses_of_text(content, lost);
    match content {
        BlockContent::Unsupported { .. } => {
            lost.insert(MarkdownLoss::UnknownBlock);
        }
        BlockContent::Image { width: Some(_), .. } => {
            lost.insert(MarkdownLoss::ImageWidth);
        }
        BlockContent::Table { rows } => {
            let is_plain = Layout::of(rows, usize::MAX).is_some_and(|layout| layout.is_plain);
            if !is_plain || !has_header_row(rows) {
                lost.insert(MarkdownLoss::TableLayout);
            }
        }
        BlockContent::Image { width: None, .. }
        | BlockContent::Paragraph { .. }
        | BlockContent::Heading { .. }
        | BlockContent::Bulleted { .. }
        | BlockContent::Numbered { .. }
        | BlockContent::Todo { .. }
        | BlockContent::Toggle { .. }
        | BlockContent::Quote { .. }
        | BlockContent::Callout { .. }
        | BlockContent::Code { .. }
        | BlockContent::Divider
        | BlockContent::File { .. }
        | BlockContent::PageLink { .. } => {}
    }
}

/// The page with other pieces in it.
fn exchange(page: &str, pieces: &[TextExchange]) -> Result<String, RewriteError> {
    let mut places: Vec<(Range<usize>, usize)> = Vec::with_capacity(pieces.len());
    for (index, piece) in pieces.iter().enumerate() {
        let start = only_place(page, &piece.old).map_err(|found| RewriteError::NotOnce {
            piece: index + 1,
            found,
        })?;
        places.push((start..start + piece.old.len(), index));
    }
    places.sort_by_key(|(place, _)| place.start);
    let mut exchanged = String::with_capacity(page.len());
    let mut end = 0;
    let mut before = 0;
    for (place, index) in places {
        if place.start < end {
            return Err(RewriteError::Overlap {
                piece: before + 1,
                other: index + 1,
            });
        }
        exchanged.push_str(page.get(end..place.start).unwrap_or_default());
        exchanged.push_str(&pieces[index].new);
        end = place.end;
        before = index;
    }
    exchanged.push_str(page.get(end..).unwrap_or_default());
    Ok(exchanged)
}

/// Where `piece` is, or how often it is there if that is not once.
fn only_place(page: &str, piece: &str) -> Result<usize, usize> {
    let mut places = page.match_indices(piece);
    let Some((first, _)) = places.next() else {
        return Err(0);
    };
    let others = places.count();
    // Two can also overlap, such as `aba` in `ababa`.
    let next = page.get(first..).and_then(|rest| {
        let (second, _) = rest.char_indices().nth(1)?;
        rest.get(second..)?.find(piece)
    });
    match others.max(usize::from(next.is_some())) {
        0 if !piece.is_empty() => Ok(first),
        others => Err(others + 1),
    }
}

/// Gives blocks the indent and the number that they had, unless Markdown would then show them in
/// another place.
struct Placer<'a> {
    old: &'a [Block],
    /// The numbers of the page as it will be, and of its Markdown.
    numbers: ListNumbers,
    new_numbers: ListNumbers,
    /// The indents of the blocks around the next one whose children are inside them in Markdown.
    hosts: Vec<u8>,
    /// The most that the indent of the next block can be.
    deepest: Indent,
}

impl<'a> Placer<'a> {
    fn new(old: &'a [Block]) -> Self {
        Self {
            old,
            numbers: ListNumbers::default(),
            new_numbers: ListNumbers::default(),
            hosts: Vec::new(),
            deepest: Indent::MIN,
        }
    }

    /// `block` has the content that it will have, `new` is its Markdown, and `old` the index of the
    /// block that it was.
    fn place(&mut self, block: &mut Block, new: &Block, old: Option<usize>) {
        let level = usize::from(new.indent.get());
        block.indent = self.indent(level, old);
        self.hosts.retain(|host| *host < block.indent.get());
        if can_have_children(&block.content) {
            self.hosts.push(block.indent.get());
        }

        self.deepest = Indent::try_from(block.indent.get() + 1).unwrap_or(Indent::MAX);

        let number = self.new_numbers.next(new.indent, &new.content);
        if let BlockContent::Numbered { start, .. } = &mut block.content
            && let Some(number) = number
        {
            *start = self.start(block.indent, number.number, old);
        }
        self.numbers.next(block.indent, &block.content);
    }

    /// An indent with which a block is inside `level` others.
    fn indent(&self, level: usize, old: Option<usize>) -> Indent {
        let old = old.map(|old| self.old[old].indent.min(self.deepest));
        let is_right = |indent: &Indent| {
            let hosts = self.hosts.iter().filter(|host| **host < indent.get());
            hosts.count() == level
        };
        old.filter(is_right).unwrap_or_else(|| {
            let host = level.checked_sub(1).and_then(|host| self.hosts.get(host));
            let indent = host.map_or(0, |host| host + 1);
            Indent::try_from(indent).unwrap_or(Indent::MAX)
        })
    }

    /// The start with which an item has this number: the old one, if it still does.
    fn start(&self, indent: Indent, number: u32, old: Option<usize>) -> Option<u32> {
        if let Some(old) = old
            && let BlockContent::Numbered { start, .. } = self.old[old].content
            && self.numbers.item(indent, start).number == number
        {
            return start;
        }
        (number != self.numbers.expected(indent)).then_some(number)
    }
}
