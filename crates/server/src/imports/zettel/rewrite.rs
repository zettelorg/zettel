//! The blocks of a page as they are in another workspace: the pages, files and threads that they name are the new ones.

use std::collections::HashMap;

use zettel_api::{
    Block, BlockContent, FileId, ImportWarning, Inline, LinkHref, LinkTarget, Mark, PageId,
    ThreadId, UserId, ViewId,
};
use zettel_doc::blocks::{SOMEBODY, known, lines_mut, view_in};
use zettel_import::{EntryState, Foreign, ZettelExport};

use super::super::blocks::{Files, WantedFile};
use super::super::source::Beside;
use super::super::tally::Tally;
use super::super::types::ordinal;

/// What stands in the place of a page that is not there. An export has no name for one that it does not have.
const NO_PAGE: &str = "(a page that was not imported)";

/// What a view of the export is called here, in the database that was made of its own.
pub(super) fn view_here(database: PageId, theirs: Foreign<ViewId>) -> ViewId {
    view_in(database, theirs.to_translate())
}

/// Writes a page anew, block by block.
pub(super) struct Rewrite<'a, R> {
    export: &'a ZettelExport<R>,
    pub(super) beside: Beside<'a>,
    files: Files,
    pub(super) tally: Tally,
    /// What each thread of the page is called now.
    pub(super) threads: HashMap<Foreign<ThreadId>, ThreadId>,
}

fn words(text: String, marks: Vec<Mark>) -> Inline {
    Inline::Text { text, marks }
}

impl<'a, R> Rewrite<'a, R> {
    pub(super) fn new(export: &'a ZettelExport<R>, beside: Beside<'a>) -> Self {
        Self {
            export,
            beside,
            files: Files::new(beside.max_file_bytes),
            tally: Tally::default(),
            threads: HashMap::new(),
        }
    }

    pub(super) fn export(&self) -> &'a ZettelExport<R> {
        self.export
    }

    /// The files that the page needs now, and what was lost.
    pub(super) fn end(self) -> (Vec<WantedFile>, Tally) {
        (self.files.wanted, self.tally)
    }

    /// The new page in the place of one of the export, or of an earlier one, for whoever says by another word that there is none.
    pub(super) fn find_page(&self, page: Foreign<PageId>) -> Option<PageId> {
        let places = self.beside.places;
        match self.export.place(page) {
            Some(place) => places.page(ordinal(place)),
            None => places.earlier(&page.as_text()),
        }
    }

    /// The new page in the place of one of the export, or of an earlier one. `said` are the words of a link to it.
    fn page(&mut self, page: Foreign<PageId>, said: &str) -> Option<PageId> {
        let found = self.find_page(page);
        if found.is_none() {
            self.tally.tell(ImportWarning::LinkUnresolved, said, 1);
        }
        found
    }

    /// The new file in the place of one of the export. A file of another page gets a copy on this one. `lacks` is what to
    /// say if the export does not have it, and what its page calls it.
    pub(super) fn file(
        &mut self,
        file: Foreign<FileId>,
        (lacks, said): (ImportWarning, &str),
    ) -> Option<FileId> {
        let Some(file) = self.export.file(file) else {
            self.tally.tell(lacks, said, 1);
            return None;
        };
        let most = self.beside.max_file_bytes;
        match self.export.archive().state(&file.entry, most) {
            EntryState::Present { .. } => {
                let name = file.name.as_str();
                self.files.entry(&file.entry, name, &mut self.tally)
            }
            EntryState::TooLarge { .. } => {
                self.tally.once(ImportWarning::FilesLeftOut);
                None
            }
            EntryState::UnknownPacking | EntryState::Missing => {
                self.tally.tell(lacks, file.name.as_str(), 1);
                None
            }
        }
    }

    /// What somebody is called, where the export has their name.
    fn name_of(&self, person: Foreign<UserId>) -> &'a str {
        let name = self.export.person(person);
        name.map_or(SOMEBODY, |name| name.as_str())
    }

    /// The blocks of a page, with ids of this server alone. Each kind of block and each mark says below what becomes of
    /// its ids, so a new one does not compile before somebody has decided.
    pub(super) fn blocks(&mut self, blocks: Foreign<Vec<Block>>) -> Vec<Block> {
        let blocks = blocks
            .to_translate()
            .into_iter()
            .map(|block| self.block(block));
        blocks.collect()
    }

    fn block(&mut self, mut block: Block) -> Block {
        match &mut block.content {
            BlockContent::Image { file_id, alt, .. } => {
                let lacks = (ImportWarning::MissingImage, alt.as_str());
                *file_id = file_id.and_then(|id| self.file(Foreign::new(id), lacks));
            }
            BlockContent::File { file_id, name } => {
                let lacks = (ImportWarning::MissingAttachment, name.as_str());
                *file_id = file_id.and_then(|id| self.file(Foreign::new(id), lacks));
            }
            BlockContent::PageLink { page_id } => match self.page(Foreign::new(*page_id), "") {
                Some(page) => *page_id = page,
                None => {
                    let text = vec![words(NO_PAGE.to_owned(), Vec::new())];
                    block.content = BlockContent::Paragraph { text };
                }
            },
            BlockContent::Database { page_id, view_id } => {
                match self.page(Foreign::new(*page_id), "") {
                    Some(page) => {
                        *page_id = page;
                        *view_id = view_id.map(|view| view_here(page, Foreign::new(view)));
                    }
                    None => {
                        let text = vec![words(NO_PAGE.to_owned(), Vec::new())];
                        block.content = BlockContent::Paragraph { text };
                    }
                }
            }
            BlockContent::Unsupported { .. } => {
                self.tally.once(ImportWarning::UnsupportedElement);
                block = known(&block);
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
            | BlockContent::Contents
            | BlockContent::LinkPreview { .. }
            | BlockContent::Embed { .. }
            | BlockContent::Table { .. } => {}
        }
        for line in lines_mut(&mut block.content) {
            self.line(line, Where::OnThePage);
        }
        block
    }

    pub(super) fn line(&mut self, line: &mut [Inline], place: Where) {
        for inline in line {
            match inline {
                Inline::Text { text, marks } => {
                    marks.retain_mut(|mark| self.mark(mark, (place, text)));
                }
                Inline::LineBreak => {}
                Inline::Mention { user_id, .. } => {
                    self.tally.once(ImportWarning::MentionAsText);
                    *inline = words(
                        format!("@{}", self.name_of(Foreign::new(*user_id))),
                        Vec::new(),
                    );
                }
                Inline::PageLink { page_id } => match self.page(Foreign::new(*page_id), "") {
                    Some(page) => *page_id = page,
                    None => *inline = words(NO_PAGE.to_owned(), Vec::new()),
                },
            }
        }
    }

    /// Whether the mark stays.
    fn mark(&mut self, mark: &mut Mark, (place, text): (Where, &str)) -> bool {
        match mark {
            Mark::Link { href } => match self.address(href, (place, text)) {
                Some(address) => {
                    *href = address;
                    true
                }
                None => false,
            },
            Mark::Comment { thread_id } => match self.threads.get(&Foreign::new(*thread_id)) {
                Some(thread) => {
                    *thread_id = *thread;
                    true
                }
                None => false,
            },
            Mark::Bold
            | Mark::Italic
            | Mark::Underline
            | Mark::Strike
            | Mark::Code
            | Mark::Math
            | Mark::Color { .. } => true,
        }
    }

    pub(super) fn address(
        &mut self,
        href: &LinkHref,
        (place, said): (Where, &str),
    ) -> Option<LinkHref> {
        match (href.target(), place) {
            (LinkTarget::Page(page), _) => self.page(Foreign::new(page), said).map(LinkHref::page),
            (LinkTarget::File(file), Where::OnThePage) => {
                let file = self.file(Foreign::new(file), (ImportWarning::MissingAttachment, said));
                file.map(LinkHref::file)
            }
            // A file is there for as long as its page shows it, and neither a comment nor a value does that.
            (LinkTarget::File(_), Where::BesideThePage) => {
                self.tally.tell(ImportWarning::LinkUnresolved, said, 1);
                None
            }
            (LinkTarget::Web(_), _) => Some(href.clone()),
        }
    }
}

/// Where a line or an address is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Where {
    OnThePage,
    /// In a comment, or in a value.
    BesideThePage,
}
