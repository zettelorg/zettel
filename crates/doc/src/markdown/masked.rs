//! Text for a language model that is to change it, and what the model makes of it.
//!
//! A model gets the words, the Markdown around them and no address: for each link, mention, page, picture and file there
//! is a number, and [`Masked`] alone knows what it stands for. So nothing of where a text leads goes to a provider, and
//! whatever comes back can lead only to where the text led before. What the model leaves out is left out, and a number
//! that it makes up is nothing: the words stay.
//!
//! What Markdown cannot say is not lost either, where a block is still the same one: see [`rewrite()`].

use std::collections::BTreeSet;

use uuid::Uuid;
use zettel_api::{
    Block, BlockContent, BlockId, FileId, Inline, LinkHref, LinkTarget, Mark, PageId, UserId,
    kept_of_answer,
};

use super::{Names, RenderError, Rewrite, RewriteError, parse, render, rewrite};
use crate::blocks::lines_mut;

/// The ids that stand for something here: this one and a number. No server makes an id like it.
const NOBODY: u128 = 0x5a45_5454_454c_8000_8000_0000_0000_0000;
/// The most that one text has of a kind.
const MOST: u128 = 1 << 32;
/// Where a link leads for a model. No site can have a name that ends so.
const LINK: &str = "https://link.invalid/";
/// What stands before an id in the Markdown of a page.
const SCHEMES: [&str; 3] = ["zettel:page/", "zettel:user/", "zettel:file/"];

fn stand_in(place: usize) -> Uuid {
    Uuid::from_u128(NOBODY | place as u128)
}

fn place_of(id: Uuid) -> Option<usize> {
    let number = id.as_u128().checked_sub(NOBODY)?;
    (number < MOST).then(|| usize::try_from(number).ok())?
}

/// The place of `item`, which it gets if it has none.
fn numbered<T: PartialEq>(all: &mut Vec<T>, item: T) -> usize {
    all.iter().position(|it| *it == item).unwrap_or_else(|| {
        all.push(item);
        all.len() - 1
    })
}

/// What the numbers stand for, by their places.
#[derive(Debug, Clone, Default)]
struct Held {
    links: Vec<LinkHref>,
    pages: Vec<PageId>,
    files: Vec<FileId>,
    /// Each mention by itself: the same person can be mentioned twice.
    mentions: Vec<(Option<BlockId>, UserId)>,
}

impl Held {
    fn hide_line(&mut self, line: &mut Vec<Inline>) {
        for piece in line {
            match piece {
                Inline::Text { marks, .. } => {
                    marks.retain(|mark| !matches!(mark, Mark::Comment { .. }));
                    for mark in marks {
                        if let Mark::Link { href } = mark {
                            let place = numbered(&mut self.links, href.clone());
                            *href = link(place).unwrap_or_else(|| href.clone());
                        }
                    }
                }
                Inline::Mention { id, user_id } => {
                    self.mentions.push((id.take(), *user_id));
                    *user_id = UserId(stand_in(self.mentions.len() - 1));
                }
                Inline::PageLink { page_id } => {
                    *page_id = PageId(stand_in(numbered(&mut self.pages, *page_id)));
                }
                Inline::LineBreak => {}
            }
        }
    }

    fn hide(&mut self, block: &mut Block) {
        for line in lines_mut(&mut block.content) {
            self.hide_line(line);
        }
        match &mut block.content {
            BlockContent::PageLink { page_id } => {
                *page_id = PageId(stand_in(numbered(&mut self.pages, *page_id)));
            }
            BlockContent::Image {
                file_id: Some(file),
                ..
            }
            | BlockContent::File {
                file_id: Some(file),
                ..
            } => *file = FileId(stand_in(numbered(&mut self.files, *file))),
            BlockContent::Image { file_id: None, .. }
            | BlockContent::File { file_id: None, .. }
            | BlockContent::Code { .. }
            | BlockContent::Html { .. }
            | BlockContent::Paragraph { .. }
            | BlockContent::Heading { .. }
            | BlockContent::Bulleted { .. }
            | BlockContent::Numbered { .. }
            | BlockContent::Todo { .. }
            | BlockContent::Toggle { .. }
            | BlockContent::Quote { .. }
            | BlockContent::Callout { .. }
            | BlockContent::LinkPreview { .. }
            | BlockContent::Embed { .. }
            | BlockContent::Table { .. }
            | BlockContent::Divider
            | BlockContent::Unsupported { .. } => {}
        }
    }

    fn page(&self, id: PageId) -> Option<PageId> {
        self.pages.get(place_of(id.0)?).copied()
    }

    /// Where a link of the model leads. `None` for one that it has made up.
    fn link(&self, href: &LinkHref) -> Option<LinkHref> {
        let LinkTarget::Web(address) = href.target() else {
            return None;
        };
        let number: usize = address.strip_prefix(LINK)?.parse().ok()?;
        self.links.get(number.checked_sub(1)?).cloned()
    }

    fn show_line(&self, line: &mut Vec<Inline>, told: &mut BTreeSet<usize>) {
        let shown = std::mem::take(line).into_iter().filter_map(|piece| {
            Some(match piece {
                Inline::Text { text, marks } => Inline::Text {
                    text: shortened(&text),
                    marks: marks
                        .into_iter()
                        .filter_map(|mark| match mark {
                            Mark::Link { href } => Some(Mark::Link {
                                href: self.link(&href)?,
                            }),
                            other @ (Mark::Bold
                            | Mark::Italic
                            | Mark::Underline
                            | Mark::Strike
                            | Mark::Code
                            | Mark::Color { .. }
                            | Mark::Comment { .. }) => Some(other),
                        })
                        .collect(),
                },
                Inline::Mention { id: _, user_id } => {
                    let place = place_of(user_id.0)?;
                    let (id, user_id) = self.mentions.get(place)?.clone();
                    // The same mention tells its person once. A second one is another.
                    let id = id.filter(|_| told.insert(place));
                    Inline::Mention { id, user_id }
                }
                Inline::PageLink { page_id } => Inline::PageLink {
                    page_id: self.page(page_id)?,
                },
                Inline::LineBreak => Inline::LineBreak,
            })
        });
        *line = shown.collect();
    }

    /// `None` for a block that is nothing but something made up.
    fn show(&self, mut block: Block, told: &mut BTreeSet<usize>) -> Option<Block> {
        for line in lines_mut(&mut block.content) {
            self.show_line(line, told);
        }
        match &mut block.content {
            BlockContent::PageLink { page_id } => *page_id = self.page(*page_id)?,
            BlockContent::Image {
                file_id, alt: text, ..
            }
            | BlockContent::File {
                file_id,
                name: text,
            } => {
                if let Some(id) = file_id {
                    *id = *self.files.get(place_of(id.0)?)?;
                }
                *text = shortened(text);
            }
            BlockContent::Code { text, .. } | BlockContent::Html { text, .. } => {
                *text = shortened(text);
            }
            BlockContent::Paragraph { .. }
            | BlockContent::Heading { .. }
            | BlockContent::Bulleted { .. }
            | BlockContent::Numbered { .. }
            | BlockContent::Todo { .. }
            | BlockContent::Toggle { .. }
            | BlockContent::Quote { .. }
            | BlockContent::Callout { .. }
            | BlockContent::LinkPreview { .. }
            | BlockContent::Embed { .. }
            | BlockContent::Table { .. }
            | BlockContent::Divider
            | BlockContent::Unsupported { .. } => {}
        }
        Some(block)
    }

    fn show_all(&self, blocks: Vec<Block>) -> Vec<Block> {
        let mut told = BTreeSet::new();
        let shown = blocks.into_iter();
        shown
            .filter_map(|block| self.show(block, &mut told))
            .collect()
    }
}

fn link(place: usize) -> Option<LinkHref> {
    LinkHref::parse(&format!("{LINK}{}", place + 1)).ok()
}

/// `zettel:page/3` for the id that stands for the third page: a model copies that without a mistake.
fn shortened(text: &str) -> String {
    replaced(text, |rest| {
        let id = rest.get(..uuid::fmt::Hyphenated::LENGTH)?;
        let place = place_of(Uuid::try_parse(id).ok()?)?;
        Some(((place + 1).to_string(), id.len()))
    })
}

/// The other way round.
fn lengthened(text: &str) -> String {
    replaced(text, |rest| {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        // The beginning of an id of a real page is no number.
        let goes_on = rest[digits..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '-');
        let number: usize = rest[..digits].parse().ok().filter(|_| !goes_on)?;
        Some((stand_in(number.checked_sub(1)?).to_string(), digits))
    })
}

/// `text` with something else behind every scheme for which `with` has it: what, and in place of how many bytes.
fn replaced(text: &str, with: impl Fn(&str) -> Option<(String, usize)>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((at, scheme)) = first_scheme(rest) {
        let behind = at + scheme.len();
        out.push_str(&rest[..behind]);
        rest = &rest[behind..];
        if let Some((new, length)) = with(rest) {
            out.push_str(&new);
            rest = &rest[length..];
        }
    }
    out + rest
}

fn first_scheme(text: &str) -> Option<(usize, &'static str)> {
    let found = SCHEMES
        .into_iter()
        .filter_map(|scheme| Some((text.find(scheme)?, scheme)));
    found.min_by_key(|(at, _)| *at)
}

/// Blocks as a model gets them.
#[derive(Debug, Clone)]
pub struct Masked {
    markdown: String,
    /// With the numbers in them.
    blocks: Vec<Block>,
    held: Held,
}

impl Masked {
    /// # Errors
    ///
    /// As for [`render()`].
    pub fn new(blocks: &[Block]) -> Result<Self, RenderError> {
        let mut held = Held::default();
        let mut blocks = blocks.to_vec();
        blocks.iter_mut().for_each(|block| held.hide(block));
        let markdown = render(&blocks, &Names::default())?.markdown;
        Ok(Self {
            markdown: shortened(&markdown),
            blocks,
            held,
        })
    }

    /// The text as a model gets it.
    #[must_use]
    pub fn markdown(&self) -> &str {
        &self.markdown
    }

    /// What a model has made of the whole text. A block that is still the same one has the id it had, with whatever
    /// Markdown cannot say of it.
    ///
    /// # Errors
    ///
    /// As for [`rewrite()`].
    pub fn changed(&self, answer: &str) -> Result<Vec<Block>, RewriteError> {
        let answer = lengthened(&kept_of_answer(answer));
        let names = Names::default();
        let new = rewrite(&self.blocks, &names, Rewrite::Whole(&answer))?;
        Ok(self.held.show_all(new.blocks))
    }

    /// What a model has written beside the text: none of it is a block of the text.
    ///
    /// # Errors
    ///
    /// As for [`parse()`].
    pub fn beside(&self, answer: &str) -> Result<Vec<Block>, RewriteError> {
        let answer = lengthened(&kept_of_answer(answer));
        let new = parse(&answer, &Names::default())?;
        let mut blocks = self.held.show_all(new.blocks);
        // What is written beside a mention is another one, whoever it names.
        let lines = blocks.iter_mut().flat_map(|it| lines_mut(&mut it.content));
        for piece in lines.flatten() {
            if let Inline::Mention { id, .. } = piece {
                *id = None;
            }
        }
        Ok(blocks)
    }
}

#[cfg(test)]
#[path = "masked_tests.rs"]
mod tests;
