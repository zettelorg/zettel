//! The text of a page as a visitor gets it.
//!
//! Every kind of block, mark and piece of a line is decided about here by itself, so a new one is no text for
//! visitors until somebody has thought about it. A visitor is to see a page as its writer sees it, so a kind that
//! is less than that for a visitor says why at its arm. What names something that the link does not show loses
//! its id. The words themselves stay as they were written, and a line is in as many pieces as if what was left
//! out had never been there.

use std::collections::{BTreeMap, BTreeSet};

use url::Url;
use zettel_api::{
    Block, BlockContent, DisplayName, FileId, Inline, LinkHref, LinkPreview, LinkPreviewContent,
    LinkTarget, Mark, PageId, PublicBlock, PublicContent, PublicInline, PublicLinkPreview,
    PublicMark, PublicPageRef, PublicTableCell, PublicTableRow, StoredFile, TableCell, TableRow,
    UserId, WebLink,
};
use zettel_doc::blocks::{OneLink, canonical_line};
use zettel_doc::embeds::embed_of;

use crate::Embeds;
use crate::app_error::AppError;

/// What the text may name, because its reader gets it as well.
#[derive(Debug)]
pub(super) struct Known<'a> {
    /// The address of this server.
    origin: &'a str,
    pages: BTreeSet<PageId>,
    /// Which one of the names each person has.
    people: BTreeMap<UserId, u32>,
    files: BTreeSet<FileId>,
    /// What was found behind a link that the page shows as a preview. Nothing where the server shows no previews.
    previews: BTreeMap<WebLink, PublicLinkPreview>,
    /// Whether the server shows videos and the like of other sites to anybody.
    embeds: Embeds,
}

/// An address on this server that is no public link leads a visitor nowhere, and may say what a workspace is
/// called and which pages it has.
pub(super) fn leads_inside(address: &str, origin: &str) -> bool {
    Url::parse(address).is_ok_and(|url| {
        url.origin().ascii_serialization() == origin && !url.path().starts_with("/shared/")
    })
}

impl<'a> Known<'a> {
    pub(super) fn new(
        origin: &'a str,
        (pages, people, files): (&[PublicPageRef], &[(UserId, DisplayName)], &[StoredFile]),
        previews: Vec<LinkPreview>,
        embeds: Embeds,
    ) -> Result<Self, AppError> {
        let people = people.iter().enumerate().map(|(place, (person, _))| {
            let place = u32::try_from(place).map_err(|error| AppError::Internal(error.into()))?;
            Ok::<_, AppError>((*person, place))
        });
        Ok(Self {
            origin,
            pages: pages.iter().map(|page| page.page_id).collect(),
            people: people.collect::<Result<_, _>>()?,
            files: files.iter().map(|file| file.id).collect(),
            previews: previews.into_iter().filter_map(for_visitor).collect(),
            embeds,
        })
    }

    fn page(&self, page: PageId) -> Option<PageId> {
        self.pages.get(&page).copied()
    }

    fn file(&self, file: FileId) -> Option<FileId> {
        self.files.get(&file).copied()
    }

    fn leads_inside(&self, address: &str) -> bool {
        leads_inside(address, self.origin)
    }

    /// `None` for a look that says something about what the visitor does not see: then the text has none.
    fn mark(&self, mark: Mark) -> Option<PublicMark> {
        Some(match mark {
            Mark::Bold => PublicMark::Bold,
            Mark::Italic => PublicMark::Italic,
            Mark::Underline => PublicMark::Underline,
            Mark::Strike => PublicMark::Strike,
            Mark::Code => PublicMark::Code,
            Mark::Math => PublicMark::Math,
            Mark::Link { href } => return self.link(href),
            Mark::Color { text, background } => PublicMark::Color { text, background },
            Mark::Comment { thread_id: _ } => return None,
        })
    }

    fn link(&self, href: LinkHref) -> Option<PublicMark> {
        match href.target() {
            LinkTarget::Page(page) => {
                let page_id = self.page(page)?;
                Some(PublicMark::Page { page_id })
            }
            LinkTarget::File(file) => {
                let file_id = self.file(file)?;
                Some(PublicMark::File { file_id })
            }
            LinkTarget::Web(address) if self.leads_inside(address) => None,
            LinkTarget::Web(_) => Some(PublicMark::Link { href }),
        }
    }

    fn inline(&self, inline: Inline) -> PublicInline {
        match inline {
            Inline::Text { text, marks } => PublicInline::Text {
                text,
                marks: marks
                    .into_iter()
                    .filter_map(|mark| self.mark(mark))
                    .collect(),
            },
            Inline::LineBreak => PublicInline::LineBreak,
            Inline::Mention { id: _, user_id } => PublicInline::Mention {
                person: self.people.get(&user_id).copied(),
            },
            Inline::PageLink { page_id } => PublicInline::PageLink {
                page_id: self.page(page_id),
            },
        }
    }

    /// Without the marks that a visitor does not get.
    fn shown(&self, inline: Inline) -> Inline {
        match inline {
            Inline::Text { text, mut marks } => {
                marks.retain(|mark| self.mark(mark.clone()).is_some());
                Inline::Text { text, marks }
            }
            Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => inline,
        }
    }

    /// A mark that is left out leaves no seam: the pieces of text on its two sides are one piece again, or
    /// their number and their lengths would say where a comment begins and ends.
    fn line(&self, line: Vec<Inline>) -> Vec<PublicInline> {
        let shown: Vec<Inline> = line.into_iter().map(|inline| self.shown(inline)).collect();
        let joined = canonical_line(&shown).into_iter();
        joined.map(|inline| self.inline(inline)).collect()
    }

    /// What was found behind the one link of a line, and where the card leads. None for a link into this server,
    /// which is text like the same link in any line.
    fn card(&self, line: &[Inline]) -> Option<(WebLink, PublicLinkPreview)> {
        let link = OneLink::of(line)?;
        let href = link.href();
        let shown = self.previews.get(href)?;
        (!self.leads_inside(href.as_str())).then(|| (href.clone(), shown.clone()))
    }

    /// Where the one link of a line leads that is shown as a video, a map or the like, if there is such a thing behind it, with the
    /// picture that stands there until the visitor asks for it. Their browser makes the address of the frame, by the same rules as for
    /// a member, and loads nothing of it before.
    fn player(&self, line: &[Inline]) -> Option<(WebLink, Option<FileId>)> {
        let link = OneLink::of(line)?;
        let href = link.href();
        let is_shown = match self.embeds {
            Embeds::On => embed_of(&href.clone().into()).is_some(),
            Embeds::Off => false,
        };
        let picture = || self.previews.get(href).and_then(|shown| shown.picture);
        is_shown.then(|| (href.clone(), picture()))
    }

    fn row(&self, row: TableRow) -> PublicTableRow {
        let cells = row.cells.into_iter().map(|cell| {
            let TableCell {
                kind,
                columns,
                rows,
                text,
            } = cell;
            PublicTableCell {
                kind,
                columns,
                rows,
                text: self.line(text),
            }
        });
        PublicTableRow {
            cells: cells.collect(),
        }
    }

    fn content(&self, content: BlockContent) -> PublicContent {
        use {BlockContent as B, PublicContent as P};
        match content {
            B::Paragraph { text } => P::Paragraph {
                text: self.line(text),
            },
            B::Heading { level, text } => P::Heading {
                level,
                text: self.line(text),
            },
            B::Bulleted { text } => P::Bulleted {
                text: self.line(text),
            },
            B::Numbered { start, text } => P::Numbered {
                start,
                text: self.line(text),
            },
            B::Todo { state, text } => P::Todo {
                state,
                text: self.line(text),
            },
            B::Toggle { text } => P::Toggle {
                text: self.line(text),
            },
            B::Quote { text } => P::Quote {
                text: self.line(text),
            },
            B::Callout { icon, color, text } => P::Callout {
                icon,
                color,
                text: self.line(text),
            },
            B::Code {
                language,
                long_lines,
                text,
            } => P::Code {
                language,
                long_lines,
                text,
            },
            B::Html { height, text } => P::Html { height, text },
            B::Divider => P::Divider,
            B::Contents => P::Contents,
            B::Image {
                file_id,
                alt,
                width,
                align,
            } => P::Image {
                file_id: file_id.and_then(|file| self.file(file)),
                alt,
                width,
                align,
            },
            B::File { file_id, name } => P::File {
                file_id: file_id.and_then(|file| self.file(file)),
                name,
            },
            // Of a database a visitor gets the link alone: its rows and their values are not in this text.
            B::PageLink { page_id } | B::Database { page_id, .. } => P::PageLink {
                page_id: self.page(page_id),
            },
            // A card where there is something to show on it. Else the block is its line, with the words that
            // somebody wrote, as it is for a member whose server shows no previews.
            B::LinkPreview { text } => match self.card(&text) {
                Some((href, shown)) => P::LinkPreview { href, shown },
                None => P::Paragraph {
                    text: self.line(text),
                },
            },
            B::Embed { text } => match self.player(&text) {
                Some((href, picture)) => P::Embed { href, picture },
                None => P::Paragraph {
                    text: self.line(text),
                },
            },
            B::Table { rows } => P::Table {
                rows: rows.into_iter().map(|row| self.row(row)).collect(),
            },
            B::Unsupported { name: _, text } => P::Unsupported { text },
        }
    }
}

/// What a visitor gets of a preview: what was found, without when, and nothing of one where nothing was.
fn for_visitor(preview: LinkPreview) -> Option<(WebLink, PublicLinkPreview)> {
    let LinkPreviewContent {
        title,
        description,
        host,
        picture,
        fetched_at: _,
    } = preview.shown?;
    let shown = PublicLinkPreview {
        title,
        description,
        host,
        picture,
    };
    Some((preview.href, shown))
}

pub(super) fn for_visitors(blocks: Vec<Block>, known: &Known<'_>) -> Vec<PublicBlock> {
    let blocks = blocks.into_iter().map(|block| {
        let Block {
            id: _,
            indent,
            content,
        } = block;
        PublicBlock {
            indent,
            content: known.content(content),
        }
    });
    blocks.collect()
}

#[cfg(test)]
#[path = "text_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "text_links_tests.rs"]
mod link_tests;
