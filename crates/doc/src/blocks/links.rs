//! What a page refers to.

use std::collections::BTreeSet;

use zettel_api::{Block, BlockContent, FileId, Inline, LinkTarget, Mark, PageId, UserId};

use super::lines::lines;

/// The pages, files and people that a page names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Links {
    pub pages: BTreeSet<PageId>,
    /// Images included.
    pub files: BTreeSet<FileId>,
    pub people: BTreeSet<UserId>,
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
        match content {
            BlockContent::Image { file_id, .. } | BlockContent::File { file_id, .. } => {
                self.files.extend(file_id);
            }
            BlockContent::PageLink { page_id } => {
                self.pages.insert(*page_id);
            }
            BlockContent::Paragraph { .. }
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
            LinkTarget::Web(_) => {}
        }
    }
}
