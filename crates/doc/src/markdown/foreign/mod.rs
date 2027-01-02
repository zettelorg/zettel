//! Markdown that somebody has written in another program, in files that link to each other.
//!
//! It goes through the same parser and becomes blocks by the same code as all Markdown here. What is between the two
//! is [`events`]: it puts pages and files in the place of addresses, and says in the words of a page what a dialect has
//! beyond Markdown. Whatever it cannot say stays as text or is counted: see [`Changed`].
//!
//! No id in such a text is one of ours. An address `zettel:page/…` in it is an odd address, and leads nowhere.

mod callout;
mod changes;
mod comments;
mod decorate;
mod events;
mod glance;
mod html;

use pulldown_cmark::{Options, Parser, TextMergeWithOffset};
use zettel_api::{Block, BlockContent, FileId, ImageWidth, Inline, PageId};

use self::events::Reader;
use super::inline::State;
use super::parse::{Builder, ParseError, Parsed, definitions};
use super::{Losses, Names, Reading};
pub use changes::{Changes, Told};
pub use glance::{Glance, glance};

/// How wide the text of a page is in the programs that say the width of a picture in pixels, about.
const TEXT_WIDTH: u32 = 720;

/// Whose Markdown it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    /// CommonMark and what GitHub has beyond it.
    Markdown,
    /// That with links between notes by their names, `==highlights==`, `%%comments%%` and more kinds of callouts. The end of a
    /// line is the end of a line there.
    Obsidian,
    /// That of Notion, which is [`Dialect::Markdown`], but for the end of a line: it is one there as well.
    Notion,
}

impl Dialect {
    fn options(self) -> Options {
        let common = Options::ENABLE_TABLES
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_GFM
            | Options::ENABLE_FOOTNOTES
            | Options::ENABLE_MATH;
        match self {
            Self::Markdown | Self::Notion => common,
            Self::Obsidian => common | Options::ENABLE_WIKILINKS,
        }
    }
}

/// How a text names something, without the part after a `#`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Address<'a> {
    /// Of a link or a picture: the way to a file from this one, written as in an address on the web.
    Relative(&'a str),
    /// In double brackets: the name of a file, or the end of its path.
    Name(&'a str),
    /// A picture that is written into its address, which begins with `data:`.
    Embedded(&'a str),
}

/// What an address leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Leads {
    Page {
        page: PageId,
        title: String,
    },
    File {
        file: FileId,
        name: String,
    },
    /// A file that a page can show.
    Picture {
        file: FileId,
        name: String,
    },
    /// To nothing that is here. Whoever says so has counted it.
    Nowhere,
}

/// Knows what is around a text. It is asked once for each link, in their order.
pub trait Surroundings {
    fn leads(&mut self, address: Address<'_>) -> Leads;

    /// Whether an address on the web is that of something which is around the text. Then it is asked about as
    /// [`Address::Relative`]. Some programs write the links between their own pages so.
    fn has_on_the_web(&mut self, _address: &str) -> bool {
        false
    }
}

/// What is different on the page from what the text says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Changed {
    /// The part of a link after the `#`, which names a heading or a block, or such a name itself.
    Anchor,
    /// An address that no link can have stands behind the text.
    AddressAsText,
    /// Another note that this one shows. It is a link.
    EmbedAsLink,
    /// A picture on the web. It is a link, because loading it would tell its server who reads.
    RemotePictureAsLink,
    /// A picture inside of words that are bold or the like. It is a link.
    PictureAsLink,
    /// Another file for the same picture, such as one for a dark screen. Only the usual one is there.
    PictureVersion,
    /// A picture in a heading or a table. It comes after that.
    PictureMoved,
    /// What only its author was to see.
    CommentRemoved,
    /// Signs of a comment that nobody can say the end of. They stay, with what is behind them.
    CommentUnclear,
    /// A task that is neither open nor done. It is open.
    TaskState,
    /// It is a note.
    UnknownCallout,
    /// It is a toggle.
    FoldedCallout,
    FootnoteAsText,
    HtmlAsText,
}

/// A text as blocks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Foreign {
    /// None of them has an id.
    pub blocks: Vec<Block>,
    pub lost: Losses,
    pub changed: Changes,
}

/// The nearest width of a page to one in pixels.
#[must_use]
pub fn picture_width(pixels: u32) -> ImageWidth {
    let (least, most) = (ImageWidth::MIN.get(), ImageWidth::MAX.get());
    let percent = pixels.saturating_mul(100) / TEXT_WIDTH;
    let percent = u8::try_from(percent).unwrap_or(most).clamp(least, most);
    ImageWidth::try_from(percent).unwrap_or(ImageWidth::MAX)
}

/// The memory that [`read_foreign`] takes for a while, with what comes of it.
#[must_use]
pub fn weigh_foreign(markdown: &str) -> usize {
    /// A highlight is a piece of its line, and so is what stands beside it.
    const PER_HIGHLIGHT: usize = 250;
    /// So does an address, which is there as text and as a link.
    const PER_ADDRESS: usize = 600;
    let signs = markdown.matches("==").count();
    let addresses = markdown.matches("http").count();
    // An address can be a picture, which is there as text a few times.
    super::weigh_markdown(markdown)
        + 4 * markdown.len()
        + signs * PER_HIGHLIGHT
        + addresses * PER_ADDRESS
}

/// Reads a text from elsewhere, which has at most `max_blocks` blocks. Ask before whether there is memory for it:
/// [`weigh_foreign`].
///
/// # Errors
///
/// When it has more blocks.
pub fn read_foreign(
    markdown: &str,
    dialect: Dialect,
    around: &mut dyn Surroundings,
    max_blocks: usize,
) -> Result<Foreign, ParseError> {
    let mut changed = Changes::default();
    let markdown = match dialect {
        Dialect::Markdown | Dialect::Notion => markdown.into(),
        Dialect::Obsidian => comments::without(markdown, &mut changed),
    };
    let parser = Parser::new_ext(&markdown, dialect.options());
    let definitions = definitions(&parser);
    let events = TextMergeWithOffset::new(parser.into_offset_iter());
    let (names, reading) = (Names::default(), Reading::Page);
    let builder = Builder::new(
        (&markdown, definitions),
        State::new(&names, &reading),
        max_blocks,
    );
    let steps = Reader::new(events, dialect, (around, &mut changed));
    let Parsed {
        mut blocks, lost, ..
    } = builder.without_ids().read(steps)?;
    if dialect == Dialect::Obsidian {
        let anchors = decorate::all(&mut blocks);
        changed.count(Changed::Anchor, anchors);
    }
    Ok(Foreign {
        blocks,
        lost,
        changed,
    })
}

/// How many pictures and pieces of text between them one line can have.
const MOST_IN_LINE: usize = 100;

/// What has blocks of its own on a page, in one line. `None` if it is something that no line can have.
fn in_line(blocks: Vec<Block>) -> Option<Vec<Inline>> {
    let to_file = |file: Option<FileId>, name: String| {
        let href = zettel_api::LinkHref::file(file?);
        Some(Inline::Text {
            text: name,
            marks: vec![zettel_api::Mark::Link { href }],
        })
    };
    let mut line = crate::blocks::Line::default();
    let mut has_gap = true;
    for block in blocks {
        if !has_gap {
            line.push_text(" ", &[]);
        }
        has_gap = matches!(&block.content, BlockContent::Paragraph { text }
            if matches!(text.last(), Some(Inline::Text { text, .. }) if text.ends_with(char::is_whitespace)));
        match block.content {
            BlockContent::Paragraph { text } => text.into_iter().for_each(|it| line.push(it)),
            BlockContent::PageLink { page_id } | BlockContent::Database { page_id, .. } => {
                line.push(Inline::PageLink { page_id })
            }
            BlockContent::File { file_id, name } => line.push(to_file(file_id, name)?),
            BlockContent::Image { file_id, alt, .. } => {
                let name = if alt.is_empty() {
                    "Picture".to_owned()
                } else {
                    alt
                };
                line.push(to_file(file_id, name)?);
            }
            BlockContent::Heading { .. }
            | BlockContent::Bulleted { .. }
            | BlockContent::Numbered { .. }
            | BlockContent::Todo { .. }
            | BlockContent::Toggle { .. }
            | BlockContent::Quote { .. }
            | BlockContent::Callout { .. }
            | BlockContent::Code { .. }
            | BlockContent::Html { .. }
            | BlockContent::Divider
            | BlockContent::Contents
            | BlockContent::LinkPreview { .. }
            | BlockContent::Embed { .. }
            | BlockContent::Table { .. }
            | BlockContent::Unsupported { .. } => return None,
        }
    }
    Some(line.finish())
}

/// Reads one line, such as the value of a property: its links are links, and everything else is as it is written.
pub fn read_foreign_line(
    line: &str,
    dialect: Dialect,
    around: &mut dyn Surroundings,
) -> (Vec<Inline>, Changes) {
    let is_name = dialect == Dialect::Obsidian && line.contains("[[");
    let is_web = ["http://", "https://"]
        .iter()
        .any(|web| line.starts_with(web));
    if is_name
        && let Ok(Foreign {
            blocks, changed, ..
        }) = read_foreign(line, dialect, around, MOST_IN_LINE)
        && let Some(text) = in_line(blocks)
    {
        return (text, changed);
    }
    let marks = zettel_api::LinkHref::parse(line).ok().filter(|_| is_web);
    let marks = marks.map(|href| zettel_api::Mark::Link { href });
    let mut text = crate::blocks::Line::default();
    text.push_text(line, &marks.into_iter().collect::<Vec<_>>());
    (text.finish(), Changes::default())
}

#[cfg(test)]
mod tests;
