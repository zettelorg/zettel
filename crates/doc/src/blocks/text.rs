//! The text of a page, for search.

use zettel_api::{Block, BlockContent, Inline};

use super::line::{clean, single_line};

/// Stands in front of a line that is a heading.
const HEADING: char = '\u{1}';

/// The text of a page, a line for each part of it that belongs together: a block of text, a line of
/// code, a table cell, a file name or the description of an image.
///
/// Page links and mentions leave no trace but a space, because what they show depends on the reader.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchText(String);

impl SearchText {
    /// Longer text is cut after the last line that fits. A single line longer than this is left out
    /// alone.
    pub const MAX_BYTES: usize = 2 << 20;

    #[must_use]
    pub fn of(blocks: &[Block]) -> Self {
        let mut text = Self::default();
        for block in blocks {
            if !text.add(&block.content) {
                break;
            }
        }
        text
    }

    /// The text to store in the database. It has no NUL character.
    #[must_use]
    pub fn to_stored(&self) -> &str {
        &self.0
    }

    /// What [`Self::to_stored`] gave.
    #[must_use]
    pub fn from_stored(stored: String) -> Self {
        Self(stored)
    }

    /// The lines, to index or to cut a snippet from.
    pub fn lines(&self) -> impl Iterator<Item = zettel_text::Block<'_>> {
        self.0.lines().map(|line| {
            let (kind, text) = match line.strip_prefix(HEADING) {
                Some(heading) => (zettel_text::BlockKind::Heading, heading),
                None => (zettel_text::BlockKind::Text, line),
            };
            zettel_text::Block { kind, text }
        })
    }

    /// Adds what a block says. `false` means that the text is full.
    fn add(&mut self, content: &BlockContent) -> bool {
        match content {
            BlockContent::Heading { text, .. } => {
                let line = plain(text);
                line.trim().is_empty() || self.add_line(&format!("{HEADING}{}", line.trim()))
            }
            BlockContent::Paragraph { text }
            | BlockContent::Bulleted { text }
            | BlockContent::Numbered { text, .. }
            | BlockContent::Todo { text, .. }
            | BlockContent::Toggle { text }
            | BlockContent::Quote { text }
            | BlockContent::Callout { text, .. } => self.add_line(&plain(text)),
            BlockContent::Code { text, .. }
            | BlockContent::Unsupported { text, .. }
            | BlockContent::Image { alt: text, .. }
            | BlockContent::File { name: text, .. } => {
                let text = clean(text);
                text.lines().all(|line| self.add_line(&unmarked(line)))
            }
            BlockContent::Table { rows } => rows
                .iter()
                .flat_map(|row| &row.cells)
                .all(|cell| self.add_line(&plain(&cell.text))),
            BlockContent::Divider | BlockContent::PageLink { .. } => true,
        }
    }

    fn add_line(&mut self, line: &str) -> bool {
        let line = line.trim();
        if line.is_empty() || line.len() > Self::MAX_BYTES {
            return true;
        }
        let end = usize::from(!self.0.is_empty());
        if self.0.len() + end + line.len() > Self::MAX_BYTES {
            return false;
        }
        if end > 0 {
            self.0.push('\n');
        }
        self.0.push_str(line);
        true
    }
}

/// A line without the character that would make it a heading. It shows nothing.
fn unmarked(line: &str) -> String {
    line.replace(HEADING, "")
}

fn plain(line: &[Inline]) -> String {
    let text = line.iter().map(|inline| match inline {
        Inline::Text { text, .. } => text.as_str(),
        Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => " ",
    });
    unmarked(&single_line(&text.collect::<String>()))
}
