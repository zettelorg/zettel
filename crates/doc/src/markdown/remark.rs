//! What a comment says, as Markdown, and back. A comment is one line of text with line breaks in it, and no blocks.

use zettel_api::{BlockContent, Inline, MarkdownLoss};

use super::names::Book;
use super::spans::{Place, line};
use super::{Losses, Names, OtherWords, Parsed, Places};

/// Why Markdown is not what a comment can say. No text of it is left out without a word, and nothing else either but for
/// one thing: the title of a page and a mention hold no marks, so bold or italic around one is gone, and the routes that
/// take a comment say so.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RemarkError {
    /// Something that only a page has.
    #[error(
        "a comment is paragraphs of text with bold, italic, code, links and mentions, and this has {what}: write that as \
         text, or put it on the page"
    )]
    Block { what: &'static str },
    /// Something in the text that would be gone.
    #[error("a comment cannot keep {what}: leave that out")]
    Lost { what: &'static str },
    /// Something that would be gone if it were taken for the other of two things.
    #[error(transparent)]
    Unclear(#[from] OtherWords),
}

/// The line of a comment as Markdown, which [`remark`] reads as the same line. A comment has no colour and no comment on
/// it, so nothing is lost.
#[must_use]
pub fn render_remark(text: &[Inline], names: &Names) -> String {
    let places = Places::default();
    let book = Book {
        names,
        places: &places,
    };
    let mut lost = Losses::new();
    line(text, Place::Paragraph, book, &mut lost)
}

/// The line that Markdown says as a comment, which was read as [`Reading::Remark`](super::Reading::Remark). One paragraph after another is one line after another.
///
/// # Errors
///
/// For anything but paragraphs of text, for what the text of a page could not keep either, and for [`OtherWords`].
pub fn remark(parsed: Parsed) -> Result<Vec<Inline>, RemarkError> {
    if let Some(lost) = parsed.lost.iter().next() {
        return Err(RemarkError::Lost { what: words(*lost) });
    }
    if let Some(words) = parsed.unclear {
        return Err(words.into());
    }
    let mut text = Vec::new();
    for (number, block) in parsed.blocks.into_iter().enumerate() {
        if number > 0 {
            text.push(Inline::LineBreak);
        }
        text.extend(said(block.content)?);
    }
    Ok(text)
}

/// The text of a paragraph.
fn said(content: BlockContent) -> Result<Vec<Inline>, RemarkError> {
    let what = match content {
        BlockContent::Paragraph { text } => return Ok(text),
        // None of them is in what was read as a comment.
        BlockContent::PageLink { .. } | BlockContent::File { .. } => "a page or a file as a block",
        BlockContent::Database { .. } => "the rows of a database",
        BlockContent::Heading { .. } => "a heading",
        BlockContent::Bulleted { .. }
        | BlockContent::Numbered { .. }
        | BlockContent::Todo { .. } => "a list",
        BlockContent::Toggle { .. } => "a toggle",
        BlockContent::Quote { .. } | BlockContent::Callout { .. } => "a quote",
        BlockContent::Code { .. } | BlockContent::Html { .. } => "a block of code",
        BlockContent::Divider => "a line across it",
        BlockContent::Contents => "a list of the headings of a page",
        BlockContent::Image { .. } => "a picture",
        BlockContent::LinkPreview { .. } | BlockContent::Embed { .. } => {
            "a link that is to be shown as a card"
        }
        BlockContent::Table { .. } => "a table",
        BlockContent::Unsupported { .. } => "something that is not known here",
    };
    Err(RemarkError::Block { what })
}

fn words(lost: MarkdownLoss) -> &'static str {
    match lost {
        MarkdownLoss::Color => "a colour",
        MarkdownLoss::Comment => "a comment on its text",
        MarkdownLoss::ImageWidth | MarkdownLoss::ImageAlign | MarkdownLoss::Image => "a picture",
        MarkdownLoss::HtmlHeight => "HTML",
        MarkdownLoss::TableLayout | MarkdownLoss::TableAlignment => "a table",
        MarkdownLoss::Nesting | MarkdownLoss::ListNumber => "a list",
        MarkdownLoss::UnknownBlock => "something that is not known here",
        MarkdownLoss::Address => "the address of one of its links",
        MarkdownLoss::LinkTitle => "the title behind the address of a link",
        MarkdownLoss::LinkDefinition => "the definition of a link",
        MarkdownLoss::HeadingLevel => "a heading",
        MarkdownLoss::CodeInfo | MarkdownLoss::LongLines => "a block of code",
    }
}

#[cfg(test)]
#[path = "remark_tests.rs"]
mod tests;
