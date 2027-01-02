//! What the links in the Markdown of Notion lead to in this workspace.

use zettel_api::{Block, BlockContent, ImageAlign, ImportWarning};
use zettel_doc::blocks::held;
use zettel_doc::markdown::{Address, Leads, Surroundings};
use zettel_import::{Attachment, NotionExport, NotionLead};

use super::super::blocks::{Draft, Files, with_id};
use super::super::foreign::{Counts, embedded};
use super::super::source::Beside;
use super::super::tally::Tally;
use super::super::types::ordinal;

pub(super) struct Around<'a, R> {
    export: &'a NotionExport<R>,
    from: usize,
    beside: Beside<'a>,
    files: Files,
    tally: Tally,
}

impl<'a, R> Around<'a, R> {
    pub(super) fn new(export: &'a NotionExport<R>, from: usize, beside: Beside<'a>) -> Self {
        Self {
            export,
            from,
            beside,
            files: Files::new(beside.max_file_bytes),
            tally: Tally::default(),
        }
    }

    pub(super) fn draft(self, blocks: Vec<Block>) -> Draft {
        Draft {
            memory: held(&blocks),
            blocks,
            files: self.files.wanted,
            tally: self.tally,
            was_a_page: false,
        }
    }

    /// A file that the text does not show. One that is there already is not there twice.
    pub(super) fn at_the_end(&mut self, file: &Attachment) -> Option<Block> {
        let entry = file.data_file.as_ref()?;
        let name = file.title.to_string();
        let file_id = self.files.entry(entry, &name, &mut self.tally);
        let content = match &*file.role {
            "image" => BlockContent::Image {
                file_id,
                alt: name,
                width: None,
                align: ImageAlign::Start,
            },
            _ => BlockContent::File { file_id, name },
        };
        Some(with_id(content, 0))
    }

    fn page(&mut self, place: usize, address: &str) -> Leads {
        let page = self.beside.places.page(ordinal(place));
        let title = self.export.tree().notes().get(place);
        match page.zip(title) {
            Some((page, note)) => Leads::Page {
                page,
                title: note.title.to_string(),
            },
            None => self.nowhere(address),
        }
    }

    fn nowhere(&mut self, address: &str) -> Leads {
        self.tally.tell(ImportWarning::LinkUnresolved, address, 1);
        Leads::Nowhere
    }
}

impl<R> Counts for Around<'_, R> {
    fn tally(&mut self) -> &mut Tally {
        &mut self.tally
    }
}

impl<R> Surroundings for Around<'_, R> {
    fn has_on_the_web(&mut self, address: &str) -> bool {
        self.export.is_own(address)
    }

    fn leads(&mut self, address: Address<'_>) -> Leads {
        let address = match address {
            Address::Embedded(address) => {
                return embedded(address, &mut self.files, &mut self.tally);
            }
            Address::Relative(address) | Address::Name(address) => address,
        };
        match self.export.leads(self.from, address) {
            NotionLead::Page(place) => self.page(place, address),
            NotionLead::File(file) => {
                let size = self.export.archive().size_of(&file.entry);
                if size > Some(self.beside.max_file_bytes) {
                    self.tally.once(ImportWarning::FilesLeftOut);
                    return Leads::Nowhere;
                }
                let Some(id) = self.files.entry(&file.entry, &file.name, &mut self.tally) else {
                    return Leads::Nowhere;
                };
                let name = file.name.clone();
                let is_picture = self.export.tree().attachment_in(&file.entry);
                match is_picture.is_some_and(|file| &*file.role == "image") {
                    true => Leads::Picture { file: id, name },
                    false => Leads::File { file: id, name },
                }
            }
            NotionLead::Nowhere => self.nowhere(address),
        }
    }
}
