//! Collecting text and blocks while walking the markup.

use std::sync::Arc;

use crate::document::{
    Block, ImageAlign, ImageWidth, Inline, LinkTarget, Mark, Marks, TextBlock, TextKind, TextRun,
};

/// The formatting in force at some point in the markup.
#[derive(Debug, Clone, Default)]
pub(super) struct Style {
    pub(super) marks: Marks,
    pub(super) link: Option<Arc<LinkTarget>>,
    /// The width of the figure around this point, which an image in it takes on.
    pub(super) figure_width: Option<ImageWidth>,
    /// The side of that figure.
    pub(super) figure_align: Option<ImageAlign>,
}

impl Style {
    pub(super) fn linked(&self, link: Option<Arc<LinkTarget>>) -> Self {
        Self {
            link,
            ..self.clone()
        }
    }
}

/// The blocks found so far, plus the line that is still open.
#[derive(Debug, Default)]
pub(super) struct Flow {
    blocks: Vec<Block>,
    line: Line,
}

impl Flow {
    pub(super) fn text(&mut self, text: &str, style: &Style) {
        self.line.push(text, style);
    }

    /// Adds text that stands for something other than text, with a space on either side.
    pub(super) fn word(&mut self, text: &str, style: &Style) {
        let around = style.linked(None);
        self.text(" ", &around);
        self.text(text, style);
        self.text(" ", &around);
    }

    /// Whether the last thing in the open line is a formula.
    pub(super) fn ends_in_formula(&self) -> bool {
        let last = self.line.inlines.last();
        matches!(last, Some(Inline::Text(run)) if run.marks.contains(Mark::Math))
    }

    pub(super) fn line_break(&mut self) {
        self.line.trim_space();
        self.line.inlines.push(Inline::HardBreak);
    }

    /// Ends the open line. It becomes a paragraph if it has any content.
    pub(super) fn end_line(&mut self) {
        let line = std::mem::take(&mut self.line).finish();
        if !line.is_empty() {
            self.blocks
                .push(text_block(TextKind::Paragraph, line, Vec::new()));
        }
    }

    pub(super) fn block(&mut self, block: Block) {
        self.end_line();
        self.blocks.push(block);
    }

    pub(super) fn append(&mut self, blocks: Vec<Block>) {
        self.end_line();
        self.blocks.extend(blocks);
    }

    /// Puts these below the paragraph that was there last.
    pub(super) fn below(&mut self, blocks: Vec<Block>) {
        self.end_line();
        match self.blocks.last_mut() {
            Some(Block::Text(text)) => text.children.extend(blocks),
            Some(
                Block::Code(_)
                | Block::Divider
                | Block::Table(_)
                | Block::Image(_)
                | Block::File(_)
                | Block::Database { .. },
            )
            | None => self.blocks.extend(blocks),
        }
    }

    /// A value that changes whenever something is added.
    pub(super) fn position(&self) -> (usize, usize, usize) {
        let last = match self.line.inlines.last() {
            Some(Inline::Text(run)) => run.text.len(),
            Some(Inline::HardBreak) | None => 0,
        };
        (self.blocks.len(), self.line.inlines.len(), last)
    }

    /// Finished blocks so far; the open line does not count.
    pub(super) fn len(&self) -> usize {
        self.blocks.len()
    }

    pub(super) fn finish(mut self) -> Vec<Block> {
        self.end_line();
        self.blocks
    }
}

pub(super) fn text_block(kind: TextKind, line: Vec<Inline>, children: Vec<Block>) -> Block {
    Block::Text(TextBlock {
        kind,
        line,
        children,
    })
}

/// The line of a paragraph that has nothing nested in it, or the block unchanged.
pub(super) fn into_line(block: Block) -> Result<Vec<Inline>, Box<Block>> {
    match block {
        Block::Text(text) if text.kind == TextKind::Paragraph && text.children.is_empty() => {
            Ok(text.line)
        }
        Block::Text(_)
        | Block::Code(_)
        | Block::Divider
        | Block::Table(_)
        | Block::Image(_)
        | Block::File(_)
        | Block::Database { .. } => Err(Box::new(block)),
    }
}

/// Makes one text block out of a container's content: its first paragraph becomes the line, and
/// everything after it is nested.
pub(super) fn contain(kind: TextKind, blocks: Vec<Block>) -> Block {
    let mut blocks = blocks.into_iter();
    let mut first = blocks.next();
    // What is below the first paragraph comes before the next one.
    let below = match &mut first {
        Some(Block::Text(text)) if text.kind == TextKind::Paragraph => {
            std::mem::take(&mut text.children)
        }
        _ => Vec::new(),
    };
    let (line, first) = match first.map(into_line) {
        Some(Ok(line)) => (line, None),
        Some(Err(block)) => (Vec::new(), Some(*block)),
        None => (Vec::new(), None),
    };
    text_block(
        kind,
        line,
        first.into_iter().chain(below).chain(blocks).collect(),
    )
}

/// Joins paragraphs into one line, for places that hold a line but no blocks, such as a caption. If
/// there is anything else, it returns all blocks as they were.
pub(super) fn join_lines(blocks: Vec<Block>) -> Result<Vec<Inline>, Vec<Block>> {
    let lines: Vec<Result<Vec<Inline>, Box<Block>>> = blocks.into_iter().map(into_line).collect();
    if lines.iter().any(Result::is_err) {
        let paragraph = |line| text_block(TextKind::Paragraph, line, Vec::new());
        let block = |line: Result<_, Box<Block>>| line.map_or_else(|block| *block, paragraph);
        return Err(lines.into_iter().map(block).collect());
    }
    let mut joined = Vec::new();
    for line in lines.into_iter().flatten() {
        if !joined.is_empty() && !line.is_empty() {
            joined.push(Inline::HardBreak);
        }
        joined.extend(line);
    }
    Ok(joined)
}

/// A line under construction. Whitespace is collapsed the way a browser does it.
#[derive(Debug, Default)]
struct Line {
    inlines: Vec<Inline>,
}

impl Line {
    fn push(&mut self, text: &str, style: &Style) {
        let mut collapsed = String::with_capacity(text.len());
        let mut after_space = self.absorbs_space();
        for c in text.chars() {
            let is_space = c.is_ascii_whitespace();
            if !is_space {
                collapsed.push(c);
            } else if !after_space {
                collapsed.push(' ');
            }
            after_space = is_space;
        }
        if collapsed.is_empty() {
            return;
        }
        if let Some(Inline::Text(run)) = self.inlines.last_mut()
            && run.marks == style.marks
            && run.link == style.link
        {
            run.text.push_str(&collapsed);
            return;
        }
        self.inlines.push(Inline::Text(TextRun {
            text: collapsed,
            marks: style.marks,
            link: style.link.clone(),
        }));
    }

    /// Whether a space at this point would not be shown: at the start of a line, or after another.
    fn absorbs_space(&self) -> bool {
        match self.inlines.last() {
            Some(Inline::Text(run)) => run.text.ends_with(' '),
            Some(Inline::HardBreak) | None => true,
        }
    }

    fn trim_space(&mut self) {
        let Some(Inline::Text(run)) = self.inlines.last_mut() else {
            return;
        };
        if run.text.ends_with(' ') {
            run.text.pop();
        }
        if run.text.is_empty() {
            self.inlines.pop();
        }
    }

    /// The finished line. The editor fills an empty paragraph with a line break or a non-breaking
    /// space, and leaves such spaces at the ends of lines; none of them are content.
    fn finish(mut self) -> Vec<Inline> {
        self.trim_space();
        if let Some(Inline::Text(run)) = self.inlines.last_mut() {
            let length = run.text.trim_end_matches([' ', '\u{A0}']).len();
            run.text.truncate(length);
        }
        if matches!(self.inlines.last(), Some(Inline::Text(run)) if run.text.is_empty()) {
            self.inlines.pop();
        }
        if self.inlines.last() == Some(&Inline::HardBreak) {
            self.inlines.pop();
        }
        let is_filler = self.inlines.iter().all(|inline| match inline {
            Inline::Text(run) => run.text.chars().all(|c| matches!(c, ' ' | '\u{A0}')),
            Inline::HardBreak => false,
        });
        match is_filler {
            true => Vec::new(),
            false => self.inlines,
        }
    }
}
