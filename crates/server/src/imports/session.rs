//! An export that is open for some steps of its import.

use std::collections::{HashMap, HashSet};

use sha2::{Digest as _, Sha256};
use tokio_util::sync::CancellationToken;
use zettel_api::{ImportId, ItemOrdinal, PageId, PageTitle, UnlinkedChoice, WorkspaceId};
use zettel_db::imports::{ImportChoices, ImportPlaces, NotePlace};
use zettel_import::{Export, Note, NoteId, NoteTree};

use super::blocks::Neighbours;
use super::labels::Tags;
use super::memory::Share;
use super::reader::{ArchiveReader, Trouble};

/// What each earlier note takes that links can lead to.
const BYTES_PER_EARLIER: usize = 128;

/// Where the notes of an export go, by their numbers in the list, which are their places in the tree.
#[derive(Debug, Default)]
pub(super) struct Places {
    /// `None` for one that gets no page.
    pages: Vec<Option<(PageId, Option<ItemOrdinal>)>>,
    /// The notes of earlier exports.
    earlier: HashMap<NoteId, PageId>,
}

pub(super) fn index(ordinal: ItemOrdinal) -> usize {
    usize::try_from(ordinal.0).unwrap_or(usize::MAX)
}

impl Places {
    /// Fails if the notes were counted in another way when they were stored.
    pub(super) fn new(
        tree: &NoteTree,
        stored: ImportPlaces,
        earlier: Vec<(String, PageId)>,
    ) -> anyhow::Result<Self> {
        let ids = stored.places.iter().map(|place| {
            let note = tree.notes().get(index(place.ordinal));
            note.map_or("", |note| note.id.as_str())
        });
        let mut said = Sha256::new();
        for (nth, id) in ids.enumerate() {
            if nth > 0 {
                said.update(" ");
            }
            said.update(id);
        }
        anyhow::ensure!(
            said.finalize().as_slice() == stored.fingerprint,
            "the notes of the export are counted in another way than when it was analysed"
        );
        let mut places = Self::default();
        for NotePlace {
            ordinal,
            page,
            parent,
        } in stored.places
        {
            places.pages.resize(index(ordinal), None);
            places.pages.push(Some((page, parent)));
        }
        let earlier = earlier.into_iter();
        let earlier = earlier.filter_map(|(note, page)| Some((NoteId::parse(&note).ok()?, page)));
        places.earlier = earlier.collect();
        Ok(places)
    }

    pub(super) fn earlier(&self) -> HashSet<NoteId> {
        self.earlier.keys().cloned().collect()
    }

    pub(super) fn held_bytes(&self) -> usize {
        size_of_val(&*self.pages) + self.earlier.len() * BYTES_PER_EARLIER
    }

    fn at(&self, ordinal: ItemOrdinal) -> Option<(PageId, Option<ItemOrdinal>)> {
        self.pages.get(index(ordinal)).copied().flatten()
    }

    pub(super) fn page(&self, ordinal: ItemOrdinal) -> Option<PageId> {
        self.at(ordinal).map(|(page, _)| page)
    }

    /// The pages above a note, the nearest first.
    pub(super) fn above(&self, ordinal: ItemOrdinal, root: PageId) -> Vec<PageId> {
        let parent = |of: ItemOrdinal| self.at(of).and_then(|(_, parent)| parent);
        // A parent comes before its children, so this ends.
        let above = std::iter::successors(parent(ordinal), |above| parent(*above));
        let above = above.filter_map(|above| self.page(above));
        above.chain([root]).collect()
    }
}

/// Where the links in the notes of an export lead.
pub(super) struct Around<'a> {
    pub(super) tree: &'a NoteTree,
    pub(super) places: &'a Places,
}

impl Around<'_> {
    fn ordinal(&self, note: &NoteId) -> Option<ItemOrdinal> {
        u32::try_from(self.tree.place(note)?).ok().map(ItemOrdinal)
    }
}

impl Neighbours for Around<'_> {
    fn page(&self, note: &NoteId) -> Option<PageId> {
        match self.ordinal(note) {
            Some(ordinal) => self.places.page(ordinal),
            None => self.places.earlier.get(note).copied(),
        }
    }

    fn title(&self, note: &NoteId) -> Option<PageTitle> {
        let note = self.tree.note(note)?;
        Some(PageTitle::nearest(&note.title))
    }
}

/// What somebody has chosen for the pages of an import.
#[derive(Debug)]
pub(super) struct Wishes {
    pub(super) root: PageId,
    pub(super) tags: Tags,
    pub(super) unlinked: UnlinkedChoice,
}

impl Wishes {
    pub(super) fn new(root: PageId, choices: &ImportChoices) -> Self {
        Self {
            root,
            tags: Tags::new(&choices.tags),
            unlinked: choices.unlinked_attachments,
        }
    }
}

/// An export with all that its notes depend on.
#[derive(Debug)]
pub(super) struct Session<R> {
    pub(super) export: Export<R>,
    pub(super) places: Places,
    pub(super) max_file_bytes: u64,
    /// How much memory there is for the work on it.
    pub(super) room: usize,
    /// Whether this server has no more for it.
    pub(super) is_all: bool,
    /// How much one page may take that somebody opens.
    pub(super) most_of_page: usize,
}

impl<R> Session<R> {
    pub(super) fn note(&self, ordinal: ItemOrdinal) -> Option<&Note> {
        self.export.tree().notes().get(index(ordinal))
    }

    /// So much memory is there for it now. What it does not take itself is for the work on it.
    pub(super) fn give(&mut self, share: &Share) {
        self.room = share.bytes.saturating_sub(self.held_bytes());
        self.is_all = share.is_all;
    }

    /// What it takes itself.
    pub(super) fn held_bytes(&self) -> usize {
        self.export.held_bytes() + self.places.held_bytes()
    }
}

/// A session between two steps, or in the middle of one: then its share is in it as well.
#[derive(Debug)]
pub(super) struct Kept {
    pub(super) workspace: WorkspaceId,
    pub(super) import: ImportId,
    pub(super) session: Session<ArchiveReader>,
    pub(super) trouble: Trouble,
    /// Whatever is computed for it looks at this.
    pub(super) end: CancellationToken,
    /// It is given back after each step.
    pub(super) share: Option<Share>,
    /// How much it was, to have as much again.
    pub(super) share_bytes: usize,
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
