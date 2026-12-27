//! Opening an index, or finding out that it has to be built again.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use tantivy::directory::footer::Footer;
use tantivy::index::SegmentComponent;
use tantivy::{Directory, IndexMeta, IndexSettings};

use crate::broken::{Broken, Cause, reading, writing};
use crate::files::{Files, META};
use crate::index::Index;
use crate::schema::schema;
use crate::stamp::Stamp;
use crate::tokens::tokenizers;

/// What became of opening an index.
#[derive(Debug)]
#[must_use]
pub enum Opened {
    /// It is whole. Compare what it has, [`Index::stored`], with the database before anybody searches it.
    Ready(Box<Index>),
    /// Throw the folder away, whatever is in it, and fill a new index.
    Rebuild(RebuildReason),
    /// The system did not let it be read, as with [`Broken::Unavailable`]. Leave it alone and try again later.
    Unavailable(Cause),
}

/// Why an index has to be built again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RebuildReason {
    /// There is none.
    Missing,
    /// The list of its files cannot be read.
    Unreadable,
    /// It was written by another version of this program.
    Outdated,
    /// A file is missing, or not what was written.
    Damaged,
}

impl Index {
    /// Opens the index in `folder` and reads every byte of it once. There is no repair: with any doubt it
    /// has to be built again.
    pub fn open(folder: &Path) -> Opened {
        match opened(folder) {
            Ok(index) => Opened::Ready(Box::new(index)),
            Err(not) => not,
        }
    }

    /// A new, empty index in `folder`, which is made if need be. Fails if there is anything in it: files of
    /// an older index would stay for ever.
    pub fn create(folder: &Path) -> Result<Self, Broken> {
        writing(|| {
            std::fs::create_dir_all(folder)?;
            if std::fs::read_dir(folder)?.next().is_some() {
                return Err(std::io::Error::from(std::io::ErrorKind::DirectoryNotEmpty).into());
            }
            created(Files::open(folder)?)
        })
    }

    /// A new, empty index that is gone with the process.
    pub fn in_memory() -> Result<Self, Broken> {
        writing(|| created(Files::in_memory()))
    }
}

fn created(files: Files) -> tantivy::Result<Index> {
    let (schema, fields) = schema();
    let mut index = tantivy::Index::create(files.clone(), schema, IndexSettings::default())?;
    index.set_tokenizers(tokenizers());
    Index::new(index, files, fields)
}

fn opened(folder: &Path) -> Result<Index, Opened> {
    let is_there = reading(|| Ok(folder.join(META).try_exists()?));
    if !is_there.map_err(because(RebuildReason::Unreadable))? {
        return Err(Opened::Rebuild(RebuildReason::Missing));
    }
    let files = reading(|| Files::open(folder)).map_err(because(RebuildReason::Unreadable))?;
    from_files(files)
}

/// What to do about an index that cannot be read, if it is for what is in it.
fn because(reason: RebuildReason) -> impl Fn(Broken) -> Opened {
    move |broken| match broken {
        Broken::Unavailable(cause) => Opened::Unavailable(cause),
        Broken::Damaged(_) | Broken::NotWritten(_) | Broken::Elsewhere | Broken::TooMuch => {
            Opened::Rebuild(reason)
        }
    }
}

fn from_files(files: Files) -> Result<Index, Opened> {
    let (mut index, meta) = reading(|| {
        let index = tantivy::Index::open(files.clone())?;
        let meta = index.load_metas()?;
        Ok((index, meta))
    })
    .map_err(because(RebuildReason::Unreadable))?;

    let stamp = meta.payload.as_deref().map(Stamp::read);
    let Some(Ok(stamp)) = stamp else {
        return Err(Opened::Rebuild(RebuildReason::Unreadable));
    };
    let (schema, fields) = schema();
    if stamp != Stamp::OURS || index.schema() != schema {
        return Err(Opened::Rebuild(RebuildReason::Outdated));
    }
    let checked = reading(|| check(&files, &index, &meta));
    let checked = checked.map_err(because(RebuildReason::Damaged))?;
    checked.map_err(Opened::Rebuild)?;

    index.set_tokenizers(tokenizers());
    reading(|| Index::new(index, files, fields)).map_err(because(RebuildReason::Damaged))
}

/// Reads every file of the last commit.
fn check(
    files: &Files,
    index: &tantivy::Index,
    meta: &IndexMeta,
) -> tantivy::Result<Result<(), RebuildReason>> {
    // Files that are missing from this list would never be removed.
    let managed = index.directory().list_managed_files();
    let needed = needed(meta);
    if !needed.is_subset(&managed) {
        return Ok(Err(RebuildReason::Damaged));
    }
    for file in &needed {
        files.check(&file.to_string_lossy())?;
        let (footer, _) = Footer::extract_footer(files.open_read(file)?)?;
        if &footer.version != tantivy::version() {
            return Ok(Err(RebuildReason::Outdated));
        }
    }
    Ok(Ok(()))
}

/// The files that have to be there.
fn needed(meta: &IndexMeta) -> HashSet<PathBuf> {
    let mut files = meta.list_segment_files();
    for segment in &meta.segments {
        // These two are listed even where there are none.
        if !segment.has_deletes() {
            files.remove(&segment.relative_path(SegmentComponent::Delete));
        }
        files.remove(&segment.relative_path(SegmentComponent::TempStore));
    }
    files
}

#[cfg(test)]
#[path = "open_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "damage_tests.rs"]
mod damage_tests;

#[cfg(test)]
#[path = "unavailable_tests.rs"]
mod unavailable_tests;
