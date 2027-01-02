//! The text of a page, for search.

use zettel_api::{Block, BlockContent, Inline, Mark};
use zettel_text::BlockKind;

use super::line::{clean, single_line};
use super::visible::visible_text;

/// Stands in front of a line that is a heading.
const HEADING: char = '\u{1}';

/// The text of a page, a line for each part of it that belongs together: a block of text, a line of
/// code, a table cell, a file name or the description of an image.
///
/// Page links and mentions leave no trace but a space, because what they show depends on the reader.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchText(String);

impl SearchText {
    /// How much text is kept, in bytes, without the ends of lines. Longer text is cut. A search looks at
    /// [`SEARCHED_TEXT`](zettel_text::SEARCHED_TEXT), counted in the same way, and says so of a page that has more.
    /// So this keeps a little more than that: of a text that ends just there nobody could tell that it went on.
    pub const MAX_BYTES: usize = zettel_text::SEARCHED_TEXT + 1024;

    /// A line that is longer than all that is kept, such as a file somebody pasted, comes last, as far as there is
    /// room. So the rest of the page can be found.
    #[must_use]
    pub fn of(blocks: &[Block]) -> Self {
        let mut draft = Draft::default();
        for block in blocks {
            if !draft.add(&block.content) {
                break;
            }
        }
        if let Some(line) = draft.endless.take() {
            draft.push(&line, BlockKind::Text);
        }
        Self(draft.stored)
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
                Some(heading) => (BlockKind::Heading, heading),
                None => (BlockKind::Text, line),
            };
            zettel_text::Block { kind, text }
        })
    }
}

/// A text that is being put together.
#[derive(Debug, Default)]
struct Draft {
    stored: String,
    /// The bytes of the lines in there, as a search counts them.
    length: usize,
    /// The first line that is too long for any page.
    endless: Option<String>,
}

impl Draft {
    /// Adds what a block says. `false` means that the text is full.
    fn add(&mut self, content: &BlockContent) -> bool {
        match content {
            BlockContent::Heading { text, .. } => self.add_line(&plain(text), BlockKind::Heading),
            BlockContent::Paragraph { text }
            | BlockContent::Bulleted { text }
            | BlockContent::Numbered { text, .. }
            | BlockContent::Todo { text, .. }
            | BlockContent::Toggle { text }
            | BlockContent::Quote { text }
            | BlockContent::LinkPreview { text }
            | BlockContent::Embed { text }
            | BlockContent::Callout { text, .. } => self.add_line(&plain(text), BlockKind::Text),
            BlockContent::Code { text, .. }
            | BlockContent::Unsupported { text, .. }
            | BlockContent::Image { alt: text, .. }
            | BlockContent::File { name: text, .. } => {
                let text = clean(text);
                let mut lines = text.lines();
                lines.all(|line| self.add_line(&unmarked(line), BlockKind::Text))
            }
            BlockContent::Html { text, .. } => {
                let text = visible_text(&clean(text));
                let mut lines = text.lines();
                lines.all(|line| self.add_line(&unmarked(line), BlockKind::Text))
            }
            BlockContent::Table { rows } => rows
                .iter()
                .flat_map(|row| &row.cells)
                .all(|cell| self.add_line(&plain(&cell.text), BlockKind::Text)),
            BlockContent::Divider
            | BlockContent::Contents
            | BlockContent::PageLink { .. }
            | BlockContent::Database { .. } => true,
        }
    }

    fn add_line(&mut self, line: &str, kind: BlockKind) -> bool {
        let line = line.trim();
        if line.len() > SearchText::MAX_BYTES && self.endless.is_none() {
            self.endless = Some(line.to_owned());
            return true;
        }
        line.is_empty() || self.push(line, kind)
    }

    /// Adds as much of a line as there is room for. `false`: that is not all of it.
    fn push(&mut self, line: &str, kind: BlockKind) -> bool {
        let room = SearchText::MAX_BYTES.saturating_sub(self.length);
        let end = line.floor_char_boundary(room);
        if end == 0 {
            return false;
        }
        if !self.stored.is_empty() {
            self.stored.push('\n');
        }
        match kind {
            BlockKind::Heading => self.stored.push(HEADING),
            // Neither of the last two is a part of a body.
            BlockKind::Text | BlockKind::Tag | BlockKind::Comment => {}
        }
        self.stored.push_str(line.get(..end).unwrap_or_default());
        self.length += end;
        end == line.len()
    }
}

/// A line without the character that would make it a heading. It shows nothing.
fn unmarked(line: &str) -> String {
    line.replace(HEADING, "")
}

/// The line with each formula as one piece, as it is drawn: its source can have a mark on a part of it, which is then
/// several pieces that are no formulas by themselves. The marks that all of them have stay.
#[must_use]
pub fn whole_formulas(line: Vec<Inline>) -> Vec<Inline> {
    let mut whole: Vec<Inline> = Vec::with_capacity(line.len());
    for inline in line {
        if let Inline::Text { text, marks } = &inline
            && marks.contains(&Mark::Math)
            && let Some(Inline::Text {
                text: before,
                marks: shared,
            }) = whole.last_mut()
            && shared.contains(&Mark::Math)
        {
            before.push_str(text);
            shared.retain(|mark| marks.contains(mark));
            continue;
        }
        whole.push(inline);
    }
    whole
}

/// A line of text as search has it: without its marks, and with a space for each mention and each link to a page.
#[must_use]
pub fn plain(line: &[Inline]) -> String {
    let text = line.iter().map(|inline| match inline {
        Inline::Text { text, .. } => text.as_str(),
        Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => " ",
    });
    unmarked(&single_line(&text.collect::<String>()))
}
