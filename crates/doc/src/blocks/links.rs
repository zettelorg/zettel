//! What a page refers to.

use std::collections::BTreeSet;

use zettel_api::{Block, BlockContent, FileId, Inline, LinkTarget, Mark, PageId, UserId, WebLink};

use super::lines::lines;
use super::one_link::{OneLink, ShownAs};

/// The pages, files, people and other sites that a page names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Links {
    pub pages: BTreeSet<PageId>,
    /// Images included.
    pub files: BTreeSet<FileId>,
    pub people: BTreeSet<UserId>,
    /// Each address as it is written. A preview is kept for as long as its link is among these, so a new kind of
    /// block that has an address of its own adds it here.
    pub web: BTreeSet<WebLink>,
    /// Those of `web` that a block shows as a preview of where they lead.
    pub previews: BTreeSet<WebLink>,
    /// Those of `web` that a block shows as what they lead to: a video, a map or the like.
    pub embeds: BTreeSet<WebLink>,
}

/// Everything that `blocks` refer to: through blocks of their own, inside a line, and in links on
/// text.
#[must_use]
pub fn links(blocks: &[Block]) -> Links {
    let mut links = Links::default();
    for block in blocks {
        links.add(&block.content);
    }
    links
}

impl Links {
    fn add(&mut self, content: &BlockContent) {
        for line in lines(content) {
            self.add_line(line);
        }
        match OneLink::shown(content) {
            Some((ShownAs::Preview, link)) => {
                self.previews.insert(link.href().clone());
            }
            Some((ShownAs::Embed, link)) => {
                self.embeds.insert(link.href().clone());
            }
            None => {}
        }
        match content {
            BlockContent::Image { file_id, .. } | BlockContent::File { file_id, .. } => {
                self.files.extend(file_id);
            }
            BlockContent::PageLink { page_id } | BlockContent::Database { page_id, .. } => {
                self.pages.insert(*page_id);
            }
            BlockContent::LinkPreview { .. }
            | BlockContent::Embed { .. }
            | BlockContent::Paragraph { .. }
            | BlockContent::Heading { .. }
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
            | BlockContent::Table { .. }
            | BlockContent::Unsupported { .. } => {}
        }
    }

    fn add_line(&mut self, line: &[Inline]) {
        for inline in line {
            match inline {
                Inline::Text { marks, .. } => marks.iter().for_each(|mark| self.add_mark(mark)),
                Inline::Mention { user_id, .. } => {
                    self.people.insert(*user_id);
                }
                Inline::PageLink { page_id } => {
                    self.pages.insert(*page_id);
                }
                Inline::LineBreak => {}
            }
        }
    }

    fn add_mark(&mut self, mark: &Mark) {
        let Mark::Link { href } = mark else {
            return;
        };
        match href.target() {
            LinkTarget::Page(id) => {
                self.pages.insert(id);
            }
            LinkTarget::File(id) => {
                self.files.insert(id);
            }
            // `mailto:` and `tel:` lead nowhere that could be fetched.
            LinkTarget::Web(_) => self.web.extend(href.web()),
        }
    }
}
