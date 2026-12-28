//! How much a page may have on it, and how much a note.

use zettel_api::{Block, BlockContent, Inline, Mark, TableRow, WIRE_LIMITS};
use zettel_db::files::MOST_ON_A_PAGE;
use zettel_doc::blocks::weigh;

use super::Unfit;

/// How many blocks a page has at most here, with the cells of its tables, line breaks and links to pages: each
/// takes some kilobytes of memory in whatever has the page open, however little is in it.
const MOST_NODES: usize = 50_000;

const MOST_FILES: usize = 2_000;
const _: () = assert!(MOST_ON_A_PAGE == 2_000);

/// What a note may have in all, in whole pages. The largest that anybody writes have a fraction of one.
const MOST_PAGES: usize = 10;

/// What something takes on a page, about. The bytes are never more than what the document takes in the end.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::imports) struct Weight {
    blocks: usize,
    /// With the blocks.
    nodes: usize,
    bytes: usize,
    /// What it takes in the memory of a server that has the page open.
    memory: usize,
    pub(in crate::imports) files: usize,
}

impl Weight {
    /// What goes on one page if there are more, beside the line that says where it goes on.
    pub(in crate::imports) const PAGE: Self = Self {
        blocks: WIRE_LIMITS.page_blocks - 1,
        nodes: MOST_NODES - 2,
        // A document takes more than its text.
        bytes: WIRE_LIMITS.document_bytes / 2,
        memory: usize::MAX,
        files: MOST_FILES,
    };

    /// The same on a server where one page may take so much memory.
    pub(in crate::imports) fn page_within(memory: usize) -> Self {
        Self {
            memory,
            ..Self::PAGE
        }
    }

    pub(in crate::imports) fn of(blocks: &[Block]) -> Self {
        let mut weight = Self {
            memory: weigh(blocks),
            ..Self::default()
        };
        for block in blocks {
            weight.blocks += 1;
            weight.nodes += 1;
            weight.add_content(&block.content);
        }
        weight
    }

    pub(in crate::imports) fn add(&mut self, other: &Self) {
        self.blocks += other.blocks;
        self.nodes += other.nodes;
        self.bytes += other.bytes;
        self.memory += other.memory;
        self.files += other.files;
    }

    pub(in crate::imports) fn divided(self, by: usize) -> Self {
        Self {
            blocks: self.blocks / by,
            nodes: self.nodes / by,
            bytes: self.bytes / by,
            memory: self.memory / by,
            files: self.files / by,
        }
    }

    /// The same for a page that needs no line that says where it goes on.
    pub(in crate::imports) fn with_the_line(self) -> Self {
        Self {
            blocks: self.blocks + 1,
            nodes: self.nodes + 2,
            ..self
        }
    }

    pub(in crate::imports) fn is_within(&self, most: &Self) -> bool {
        self.blocks <= most.blocks
            && self.nodes <= most.nodes
            && self.bytes <= most.bytes
            && self.memory <= most.memory
            && self.files <= most.files
    }

    /// Whether a single block with this weight can be on a page at all.
    pub(in crate::imports) fn fits_alone(&self) -> bool {
        self.nodes <= Self::PAGE.nodes && self.bytes <= WIRE_LIMITS.document_bytes
    }

    /// How much memory it takes to make a document of it, and to load that once to prove that it is right.
    pub(in crate::imports) fn takes_to_make(&self) -> usize {
        let document = self.memory.saturating_mul(9) / 2;
        document.saturating_add(self.bytes.saturating_mul(6))
    }

    /// Whether only a try can tell if it fits in a document, because it takes more than this knows of.
    pub(in crate::imports) fn is_large(&self) -> bool {
        self.bytes > WIRE_LIMITS.document_bytes / 8 || self.nodes > MOST_NODES / 8
    }

    fn add_content(&mut self, content: &BlockContent) {
        match content {
            BlockContent::Code { text, .. }
            | BlockContent::Html { text, .. }
            | BlockContent::Unsupported { text, .. }
            | BlockContent::Image { alt: text, .. }
            | BlockContent::File { name: text, .. } => self.bytes += text.len(),
            BlockContent::Table { rows } => self.add_rows(rows),
            BlockContent::Divider | BlockContent::PageLink { .. } => {}
            // No import makes one. Its line is the address, under a link to the same.
            BlockContent::LinkPreview { href } | BlockContent::Embed { href } => {
                self.bytes += 2 * href.as_str().len();
            }
            BlockContent::Paragraph { text }
            | BlockContent::Heading { text, .. }
            | BlockContent::Bulleted { text }
            | BlockContent::Numbered { text, .. }
            | BlockContent::Todo { text, .. }
            | BlockContent::Toggle { text }
            | BlockContent::Quote { text }
            | BlockContent::Callout { text, .. } => self.add_line(text),
        }
    }

    fn add_rows(&mut self, rows: &[TableRow]) {
        for cell in rows.iter().flat_map(|row| &row.cells) {
            self.nodes += 1;
            self.add_line(&cell.text);
        }
    }

    fn add_line(&mut self, line: &[Inline]) {
        for inline in line {
            match inline {
                Inline::Text { text, marks } => {
                    self.bytes += text.len() + marks.iter().map(of_mark).sum::<usize>();
                }
                Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => {
                    self.nodes += 1;
                }
            }
        }
    }
}

pub(super) fn of_mark(mark: &Mark) -> usize {
    match mark {
        Mark::Link { href } => href.as_str().len(),
        Mark::Bold
        | Mark::Italic
        | Mark::Underline
        | Mark::Strike
        | Mark::Code
        | Mark::Color { .. }
        | Mark::Comment { .. } => 1,
    }
}

/// What a block takes in memory beside its text, and what a cell of a table or a link to a page does.
const BYTES_PER_NODE: usize = 300;

/// What a piece of text with its own marks takes in memory beside the text.
const BYTES_PER_PIECE: usize = 150;

/// What a note has so far, while its blocks are made. The parser can repeat a link very often, so what is
/// small there can be large here.
#[derive(Debug, Default)]
pub(super) struct Budget {
    bytes: usize,
    nodes: usize,
    pieces: usize,
    /// How much memory all of it may take.
    room: usize,
}

impl Budget {
    pub(super) fn within(room: usize) -> Self {
        Self {
            room,
            ..Self::default()
        }
    }

    pub(super) fn add_bytes(&mut self, count: usize) {
        self.bytes = self.bytes.saturating_add(count);
        self.pieces = self.pieces.saturating_add(1);
    }

    pub(super) fn add_nodes(&mut self, count: usize) {
        self.nodes = self.nodes.saturating_add(count);
    }

    /// What the blocks take in memory, about.
    pub(super) fn memory(&self) -> usize {
        let nodes = self.nodes.saturating_mul(BYTES_PER_NODE);
        let pieces = self.pieces.saturating_mul(BYTES_PER_PIECE);
        self.bytes.saturating_add(nodes).saturating_add(pieces)
    }

    /// Whether this is more than any note may have, or than there is memory for. Then nothing has to be added to it any
    /// more.
    pub(super) fn is_spent(&self) -> bool {
        self.check().is_err()
    }

    pub(super) fn check(&self) -> Result<(), Unfit> {
        let is_too_large = self.bytes > MOST_PAGES * WIRE_LIMITS.document_bytes / 2
            || self.nodes > MOST_PAGES * MOST_NODES;
        if is_too_large {
            return Err(Unfit::TooLarge);
        }
        match self.memory() > self.room {
            true => Err(Unfit::NoRoom),
            false => Ok(()),
        }
    }
}
