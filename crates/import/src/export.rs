//! An opened export.

use std::collections::HashSet;
use std::io::{Read, Seek, Write};
use std::ops::Range;

use crate::archive::{Archive, ArchiveError, EntryPath, META_FILE, Names};
use crate::convert::{Context, ConvertedNote, convert};
use crate::error::ImportError;
use crate::limits::Limits;
use crate::map;
use crate::plan::Plan;
use crate::report::SkipReason;
use crate::tree::{Broken, MetaError, NoteId, NoteTree, Relations};

/// A Trilium export whose archive has been vetted and whose metadata has been read.
///
/// Note bodies are read one at a time, so memory use does not grow with them.
#[derive(Debug)]
pub struct Export<R> {
    archive: Archive<R>,
    meta: EntryPath,
    tree: NoteTree,
    plan: Plan,
    relations: Relations,
    elsewhere: HashSet<NoteId>,
    max_body_bytes: u64,
}

impl<R: Read + Seek> Export<R> {
    /// Vets the archive and reads its metadata.
    ///
    /// # Errors
    /// [`ImportError::Archive`], [`ImportError::MissingMeta`] or [`ImportError::Meta`].
    pub fn open(reader: R, limits: &Limits) -> Result<Self, ImportError> {
        Self::of(Archive::open(reader, limits)?, limits)
    }

    /// Reads the metadata of an archive that was vetted against the same limits.
    ///
    /// # Errors
    /// [`ImportError::MissingMeta`] or [`ImportError::Meta`], and [`ImportError::Archive`] if the archive can no longer be
    /// read.
    pub fn of(mut archive: Archive<R>, limits: &Limits) -> Result<Self, ImportError> {
        let meta = EntryPath::parse(META_FILE).map_err(|_problem| ImportError::MissingMeta)?;
        if let Some(size) = archive.oversized(&meta) {
            let limit = limits.max_meta_bytes;
            let name = meta.to_string();
            return Err(ArchiveError::EntryTooLarge { name, size, limit }.into());
        }
        if !archive.contains(&meta) {
            return Err(ImportError::MissingMeta);
        }
        let limits = Limits {
            max_held_bytes: limits.max_held_bytes.saturating_sub(archive.held_bytes()),
            ..*limits
        };
        let tree = with_meta(&mut archive, &meta, |content, names| {
            NoteTree::read(content, &limits, &|path| names.known(path))
        })?;
        let plan = Plan::new(&tree, &archive, limits.max_body_bytes);
        let relations = relations(&mut archive, &meta, (&tree, &plan))?;
        if tree.held_bytes() + relations.held_bytes() > limits.max_held_bytes {
            return Err(MetaError::TooManyDetails.into());
        }
        Ok(Self {
            plan,
            relations,
            tree,
            archive,
            meta,
            elsewhere: HashSet::new(),
            max_body_bytes: limits.max_body_bytes,
        })
    }

    /// Converts one note's content.
    ///
    /// # Errors
    /// [`ImportError::UnknownNote`], [`ImportError::NotImportable`], or
    /// [`ImportError::Archive`] if the archive can no longer be read.
    pub fn convert(&mut self, id: &NoteId) -> Result<ConvertedNote, ImportError> {
        self.convert_within(id, usize::MAX)
    }

    /// Like [`Export::convert`], but without taking more memory than `room` while it does so. A short note can need a
    /// hundred times what it is long.
    ///
    /// # Errors
    /// [`ImportError::NoRoom`], or an error of [`Export::convert`].
    pub fn convert_within(
        &mut self,
        id: &NoteId,
        room: usize,
    ) -> Result<ConvertedNote, ImportError> {
        let unknown = || ImportError::UnknownNote { id: id.clone() };
        let index = self.tree.index(id).ok_or_else(unknown)?;
        let note = self.tree.note_at(index).ok_or_else(unknown)?;
        let context = Context {
            tree: &self.tree,
            plan: &self.plan,
            relations: &self.relations,
            elsewhere: &self.elsewhere,
            max_body_bytes: self.max_body_bytes,
            room,
        };
        let converted = convert(note, index, context, &mut self.archive)?;
        converted.map_err(|reason| ImportError::NotImportable {
            id: id.clone(),
            reason,
        })
    }

    /// The metadata of some notes, by their places in [`NoteTree::notes`]: exactly as exported, unknown fields included,
    /// but without the notes below each. It holds nothing that Postgres refuses, so it can be stored as `jsonb`.
    ///
    /// The metadata is read again for it, so ask for as many as go into memory: [`crate::Note::raw_bytes`] says how
    /// long each is.
    ///
    /// # Errors
    /// [`ImportError::Archive`] if the archive can no longer be read.
    pub fn raw_notes(&mut self, places: Range<usize>) -> Result<Vec<String>, ImportError> {
        let tree = &self.tree;
        with_meta(&mut self.archive, &self.meta, |content, _names| {
            tree.raw(content, places)
        })
    }

    /// Streams a file named by a [`crate::FileRef`] into `out` and returns its size.
    ///
    /// # Errors
    /// See [`Archive::copy_to`]. On an error, what was already written must be discarded.
    pub fn copy_file(
        &mut self,
        entry: &EntryPath,
        out: &mut impl Write,
    ) -> Result<u64, ArchiveError> {
        self.archive.copy_to(entry, out)
    }
}

/// The most notes that all relation maps together may have on them, and the most maps that are looked at for that.
const MOST_ON_MAPS: usize = 100_000;
const MOST_MAPS: usize = 2_000;

/// What the notes on relation maps are to each other. An export without such a map costs nothing more, and one with a thousand
/// of them one more look at the metadata.
fn relations<R: Read + Seek>(
    archive: &mut Archive<R>,
    meta: &EntryPath,
    (tree, plan): (&NoteTree, &Plan),
) -> Result<Relations, ImportError> {
    let mut on_maps = HashSet::new();
    for (looked_at, place) in plan.maps().enumerate() {
        if looked_at >= MOST_MAPS || on_maps.len() > MOST_ON_MAPS {
            return Ok(Relations::too_many());
        }
        let Some(path) = tree
            .notes()
            .get(place)
            .and_then(|map| map.data_file.as_ref())
        else {
            continue;
        };
        let content = match archive.read(path, map::MOST_BYTES) {
            Ok(content) => content,
            Err(error @ (ArchiveError::Read(_) | ArchiveError::ReadTooMuch)) => {
                return Err(error.into());
            }
            // Its page says what is wrong with it.
            Err(_unreadable) => continue,
        };
        let ids = map::notes_on(&String::from_utf8_lossy(&content)).unwrap_or_default();
        let ids = ids.iter().filter_map(|id| NoteId::parse(id).ok());
        on_maps.extend(ids.filter_map(|id| tree.index(&id)));
    }
    if on_maps.is_empty() {
        return Ok(Relations::default());
    }
    with_meta(archive, meta, |content, _names| {
        tree.relations(content, &on_maps)
    })
}

fn with_meta<R: Read + Seek, T>(
    archive: &mut Archive<R>,
    meta: &EntryPath,
    read: impl FnOnce(&mut dyn Read, &Names) -> Result<T, Broken>,
) -> Result<T, ImportError> {
    archive.stream(meta, read)?.map_err(|broken| match broken {
        Broken::Meta(error) => ImportError::Meta(error),
        Broken::Read(error) => ArchiveError::of_reading(meta, error).into(),
    })
}

impl<R> Export<R> {
    /// The notes as the metadata describes them.
    #[must_use]
    pub fn tree(&self) -> &NoteTree {
        &self.tree
    }

    /// The archive the export came in.
    #[must_use]
    pub fn archive(&self) -> &Archive<R> {
        &self.archive
    }

    /// Why this note cannot be imported. `None` if it can, or if the export does not have it.
    #[must_use]
    pub fn skip_reason(&self, id: &NoteId) -> Option<SkipReason> {
        self.plan.get(self.tree.index(id)?).err()
    }

    /// Says which notes are in other exports. Links in Trilium's own form that lead to them stay then: a collection can
    /// be exported in parts. A note that is in this export counts as that.
    pub fn know(&mut self, notes: HashSet<NoteId>) {
        self.elsewhere = notes;
    }

    /// How much memory this takes, about, without what [`Export::know`] was told.
    #[must_use]
    pub fn held_bytes(&self) -> usize {
        self.tree.held_bytes() + self.relations.held_bytes() + self.archive.held_bytes()
    }
}
