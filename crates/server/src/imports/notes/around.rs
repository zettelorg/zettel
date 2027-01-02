//! What the links of a note lead to in this workspace.

use zettel_api::{Block, FileId, ImportWarning, ItemOrdinal};
use zettel_doc::blocks::held;
use zettel_doc::markdown::{Address, Dialect, Leads, Surroundings};
use zettel_import::{EntryPath, EntryState, Thing, Vault};

use super::super::blocks::{Draft, Files};
use super::super::foreign::{Counts, embedded};
use super::super::session::index;
use super::super::source::Beside;
use super::super::tally::Tally;
use super::super::types::ordinal;

/// A note with everything that is around it.
pub(super) struct Around<'a, R> {
    pub(super) vault: &'a Vault<R>,
    from: usize,
    beside: Beside<'a>,
    files: Files,
    pub(super) tally: Tally,
}

impl<'a, R> Around<'a, R> {
    pub(super) fn new(vault: &'a Vault<R>, from: ItemOrdinal, beside: Beside<'a>) -> Self {
        Self {
            vault,
            from: index(from),
            beside,
            files: Files::new(beside.max_file_bytes),
            tally: Tally::default(),
        }
    }

    pub(super) fn dialect(&self) -> Dialect {
        self.vault.dialect()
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

    /// A file of the archive on this page. Says so if it cannot be there.
    pub(super) fn file(&mut self, entry: &EntryPath) -> Option<FileId> {
        match self
            .vault
            .archive()
            .state(entry, self.beside.max_file_bytes)
        {
            EntryState::Present { .. } => {
                self.files.entry(entry, entry.file_name(), &mut self.tally)
            }
            EntryState::TooLarge { .. } => {
                self.tally.once(ImportWarning::FilesLeftOut);
                None
            }
            EntryState::UnknownPacking | EntryState::Missing => {
                let name = entry.as_str();
                self.tally.tell(ImportWarning::MissingAttachment, name, 1);
                None
            }
        }
    }
}

impl<R> Counts for Around<'_, R> {
    fn tally(&mut self) -> &mut Tally {
        &mut self.tally
    }
}

impl<R> Surroundings for Around<'_, R> {
    fn leads(&mut self, address: Address<'_>) -> Leads {
        if let Address::Embedded(address) = address {
            return embedded(address, &mut self.files, &mut self.tally);
        }
        match self.vault.leads(self.from, address) {
            Some(Thing::File(file)) => {
                let Some(file) = self.vault.files().get(file) else {
                    return Leads::Nowhere;
                };
                let name = file.entry.file_name().to_owned();
                match (self.file(&file.entry), file.is_picture()) {
                    (None, _) => Leads::Nowhere,
                    (Some(file), true) => Leads::Picture { file, name },
                    (Some(file), false) => Leads::File { file, name },
                }
            }
            Some(Thing::Page(place)) => {
                let page = self.beside.places.page(ordinal(place));
                let title = self
                    .vault
                    .leaves()
                    .get(place)
                    .map(|leaf| leaf.title.as_str().to_owned());
                match page.zip(title) {
                    Some((page, title)) => Leads::Page { page, title },
                    None => self.nowhere(address),
                }
            }
            None => self.nowhere(address),
        }
    }
}

impl<R> Around<'_, R> {
    fn nowhere(&mut self, address: Address<'_>) -> Leads {
        let (Address::Relative(address) | Address::Name(address) | Address::Embedded(address)) =
            address;
        self.tally.tell(ImportWarning::LinkUnresolved, address, 1);
        Leads::Nowhere
    }
}
