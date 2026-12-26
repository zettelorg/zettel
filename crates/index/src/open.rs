//! Opening an index, or finding out that it has to be built again.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use tantivy::directory::footer::Footer;
use tantivy::directory::{MmapDirectory, RamDirectory};
use tantivy::index::SegmentComponent;
use tantivy::{Directory, IndexMeta, IndexSettings};

use crate::broken::{Broken, reading, writing};
use crate::index::Index;
use crate::schema::schema;
use crate::sealed::Sealed;
use crate::stamp::Stamp;
use crate::tokens::tokenizers;

/// What became of opening an index.
#[derive(Debug)]
#[must_use]
pub enum Opened {
    /// It is whole. Compare its [`Index::versions`] with the database before anybody searches it.
    Ready(Box<Index>),
    /// Throw the folder away, whatever is in it, and fill a new index.
    Rebuild(RebuildReason),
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

const META: &str = "meta.json";

impl Index {
    /// Opens the index in `folder` and reads every byte of it once. There is no repair: with any doubt it
    /// has to be built again.
    pub fn open(folder: &Path) -> Opened {
        match opened(folder) {
            Ok(index) => Opened::Ready(Box::new(index)),
            Err(reason) => Opened::Rebuild(reason),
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
            let folder = MmapDirectory::open(folder)?;
            created(Box::new(folder))
        })
    }

    /// A new, empty index that is gone with the process.
    pub fn in_memory() -> Result<Self, Broken> {
        writing(|| created(Box::new(RamDirectory::create())))
    }
}

fn created(folder: Box<dyn Directory>) -> tantivy::Result<Index> {
    let (schema, fields) = schema();
    let mut index = tantivy::Index::create(Sealed(folder), schema, IndexSettings::default())?;
    index.set_tokenizers(tokenizers());
    Index::new(index, fields)
}

fn opened(folder: &Path) -> Result<Index, RebuildReason> {
    if !folder.join(META).exists() {
        return Err(RebuildReason::Missing);
    }
    let because = |reason| move |_: Broken| reason;
    let (sealed, mut index, meta) = reading(|| {
        let sealed = Sealed(Box::new(MmapDirectory::open(folder)?));
        let index = tantivy::Index::open(sealed.clone())?;
        let meta = index.load_metas()?;
        Ok((sealed, index, meta))
    })
    .map_err(because(RebuildReason::Unreadable))?;

    let stamp = meta.payload.as_deref().map(Stamp::read);
    let Some(Ok(stamp)) = stamp else {
        return Err(RebuildReason::Unreadable);
    };
    let (schema, fields) = schema();
    if stamp != Stamp::OURS || index.schema() != schema {
        return Err(RebuildReason::Outdated);
    }
    let files = reading(|| files(&sealed, &index, &meta));
    files.map_err(because(RebuildReason::Damaged))??;

    index.set_tokenizers(tokenizers());
    reading(|| Index::new(index, fields)).map_err(because(RebuildReason::Damaged))
}

/// Looks at every file. Tantivy's own check alone is not enough: it only looks at files that are in its
/// list `.managed.json`, and says nothing of the others.
fn files(
    folder: &Sealed,
    index: &tantivy::Index,
    meta: &IndexMeta,
) -> tantivy::Result<Result<(), RebuildReason>> {
    let managed = index.directory().list_managed_files();
    let needed = needed(meta);
    if !needed.is_subset(&managed) {
        return Ok(Err(RebuildReason::Damaged));
    }
    for file in &needed {
        let (footer, _) = Footer::extract_footer(folder.open_read(file)?)?;
        if &footer.version != tantivy::version() {
            return Ok(Err(RebuildReason::Outdated));
        }
    }
    let is_whole = index.validate_checksum()?.is_empty();
    Ok(is_whole.then_some(()).ok_or(RebuildReason::Damaged))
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
