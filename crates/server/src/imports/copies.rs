//! Attachments that are the same bytes as something that the page of their note shows.
//!
//! Trilium leaves such copies behind, by the thousand: a picture that is pasted, or a note that is saved, can get another
//! attachment, and the one before stays. Nobody would miss them, and nobody could tell them from files that were
//! forgotten.

use std::collections::{HashMap, HashSet};
use std::io::{self, Read, Seek, Write};

use sha2::{Digest as _, Sha256};
use zettel_api::ItemOrdinal;
use zettel_import::{EntryPath, Export, ImportError};

use super::blocks::{FileContent, WantedFile};
use super::files::is_only_this_file;
use super::session::Session;
use super::whole::own_attachments;

type Hash = [u8; 32];

/// What a page shows, to compare others with.
enum Shown {
    Entry(EntryPath),
    /// It was written into the text of the note.
    Embedded(Hash),
}

struct Hashing(Sha256);

impl Write for Hashing {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The files that were looked at.
#[derive(Default)]
struct Hashes {
    /// `None` for one that is damaged: it is no copy of anything.
    known: HashMap<EntryPath, Option<Hash>>,
    bytes: u64,
}

impl Hashes {
    fn of<R: Read + Seek>(
        &mut self,
        export: &mut Export<R>,
        entry: &EntryPath,
    ) -> Result<Option<Hash>, ImportError> {
        if let Some(known) = self.known.get(entry) {
            return Ok(*known);
        }
        let mut hashing = Hashing(Sha256::new());
        let hash = match export.copy_file(entry, &mut hashing) {
            Ok(size) => {
                self.bytes += size;
                Some(hashing.0.finalize().into())
            }
            Err(error) if is_only_this_file(&error) => None,
            Err(error) => return Err(error.into()),
        };
        self.known.insert(entry.clone(), hash);
        Ok(hash)
    }
}

/// The attachments of a note that its page does not show, and that are copies of something that it does, by their ids.
/// Returns how many bytes had to be read for it as well: only those whose size and checksum say that they may be.
pub(super) fn copies<R: Read + Seek>(
    session: &mut Session<R>,
    ordinal: ItemOrdinal,
    files: &[WantedFile],
) -> Result<(Vec<String>, u64), ImportError> {
    let mut by_size: HashMap<u64, Vec<Shown>> = HashMap::new();
    let mut entries = HashSet::new();
    for file in files {
        let shown = match &file.content {
            FileContent::Entry(entry) => {
                entries.insert(entry.clone());
                Shown::Entry(entry.clone())
            }
            FileContent::Embedded(bytes) => Shown::Embedded(Sha256::digest(bytes).into()),
        };
        by_size.entry(session.size(file)).or_default().push(shown);
    }
    let archive = session.export.archive();
    let others = session.note(ordinal).into_iter().flat_map(own_attachments);
    let others = others.filter_map(|attachment| {
        let entry = attachment.data_file.as_ref()?;
        let size = archive
            .size_of(entry)
            .filter(|_| !entries.contains(entry))?;
        by_size
            .contains_key(&size)
            .then(|| (attachment.id.to_string(), entry.clone(), size))
    });
    let others: Vec<_> = others.collect();
    let mut hashes = Hashes::default();
    let mut copies = Vec::new();
    for (id, entry, size) in others {
        for shown in by_size.get(&size).into_iter().flatten() {
            let is_same = match shown {
                Shown::Entry(shown) if !session.export.archive().may_be_same(&entry, shown) => {
                    false
                }
                Shown::Entry(shown) => {
                    let hash = hashes.of(&mut session.export, &entry)?;
                    hash.is_some() && hash == hashes.of(&mut session.export, shown)?
                }
                Shown::Embedded(shown) => {
                    hashes.of(&mut session.export, &entry)?.as_ref() == Some(shown)
                }
            };
            if is_same {
                copies.push(id);
                break;
            }
        }
    }
    Ok((copies, hashes.bytes))
}

#[cfg(test)]
#[path = "copies_tests.rs"]
mod tests;
