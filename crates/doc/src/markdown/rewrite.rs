//! Changing a page through its Markdown.

use std::ops::Range;

use zettel_api::{Block, BlockContent, Indent, MarkdownLoss, TableRow, TextExchange};

use super::merge::{Kept, merge};
use super::pairs::{Origin, origins};
use super::parse::{MAX_BLOCKS, ParseError, Parsed, check_length, parse_within};
use super::render::{RenderError, can_have_children, render};
use super::{Losses, Names};
use crate::blocks::{ListNumbers, canonical};

/// The most pieces that are exchanged at once. Each is looked for in the whole page.
const MAX_PIECES: usize = 50;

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
    #[error("{found} pieces are too many, {max} are allowed")]
    TooManyPieces { found: usize, max: usize },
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
/// `names` have to be those of the one who changes it, with which the Markdown was written: another text
/// in a link to a page or a person is taken for the author's own, and stays. So **before a whole text is
/// written, compare [`Names::fingerprint`]** with that of the [rendering](super::Rendered::names) that was
/// read: if a page was renamed since, the text has to be read again. For pieces there is no need, as they
/// are looked for in what the page says with today's names.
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
/// A fence around the whole of a new text with the language `markdown` or `md` is taken off, if no block
/// of the page has that label.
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
    let plain = parse_within(&page, names, usize::MAX)?.blocks;
    let read = |markdown: &str| read_new(markdown, names, &plain);
    let Parsed { blocks: new, lost } = match wanted {
        Rewrite::Whole(markdown) => {
            check_length(markdown)?;
            let parsed = read(markdown)?;
            match unwrapped(&parsed, &plain) {
                Some(inside) => read(inside)?,
                None => parsed,
            }
        }
        Rewrite::Pieces(pieces) => read(&exchange(&page, pieces)?)?,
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
    let mut kept = Kept::new(lost);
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
                    let merged = merge(old, plain, &new.content, &mut kept);
                    let (had, has) = (losses(old, names)?, losses(&merged, names)?);
                    kept.lost.extend(had.difference(&has));
                    merged
                }
            };
        }
        placer.place(&mut block, new, before);
        // A level that Markdown does not show can depend on a block that is not above it any more.
        if let Some(index) = before
            && plain[index].indent == new.indent
            && block.indent < old[index].indent
        {
            kept.lost.insert(MarkdownLoss::Nesting);
        }
        blocks.push(block);
    }
    let gone = old.iter().zip(is_gone).filter(|(_, is_gone)| *is_gone);
    let mut lost = kept.lost;
    for (block, _) in gone {
        lost.extend(losses(&block.content, names)?);
    }
    Ok(Rewritten { blocks, lost })
}

/// What Markdown cannot say about a block.
fn losses(content: &BlockContent, names: &Names) -> Result<Losses, RenderError> {
    let block = Block::new(content.clone());
    Ok(render(&[block], names)?.lost)
}

/// The new Markdown as blocks. `plain` are those of the page.
///
/// The page may be larger than what is read from others, so what is new is counted on top of it.
fn read_new(markdown: &str, names: &Names, plain: &[Block]) -> Result<Parsed, ParseError> {
    let rows = plain.iter().filter_map(|block| rows_of(&block.content));
    let cells: usize = rows.flatten().map(|row| row.cells.len()).sum();
    let max_blocks = plain.len() + cells + MAX_BLOCKS;
    parse_within(markdown, names, max_blocks)
}

fn rows_of(content: &BlockContent) -> Option<&[TableRow]> {
    let BlockContent::Table { rows } = content else {
        return None;
    };
    Some(rows)
}

/// What is inside of a fence around all of the Markdown that says it is Markdown, which programs like
/// to put there. `None` if there is no such fence, or if it could be meant: the page has a block of
/// code with that label. A fence without a label is code.
fn unwrapped<'a>(new: &'a Parsed, plain: &[Block]) -> Option<&'a str> {
    let [wrapper] = new.blocks.as_slice() else {
        return None;
    };
    let is_known = plain.iter().any(|block| labelled_markdown(block).is_some());
    let has_other_info = new.lost.contains(&MarkdownLoss::CodeInfo);
    let text = labelled_markdown(wrapper).filter(|_| !is_known && !has_other_info)?;
    (!text.trim().is_empty()).then_some(text)
}

/// The text of a block of code whose language is Markdown.
fn labelled_markdown(block: &Block) -> Option<&str> {
    let BlockContent::Code {
        language: Some(language),
        text,
        ..
    } = &block.content
    else {
        return None;
    };
    matches!(language.as_str(), "markdown" | "md").then_some(text)
}

/// The page with other pieces in it.
fn exchange(page: &str, pieces: &[TextExchange]) -> Result<String, RewriteError> {
    if pieces.len() > MAX_PIECES {
        return Err(RewriteError::TooManyPieces {
            found: pieces.len(),
            max: MAX_PIECES,
        });
    }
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
