//! Everything that can be wrong with an archive.

use std::io;

use zip::result::ZipError;

use super::path::{EntryPath, PathProblem};

/// Why an archive, or one of its entries, was refused.
#[derive(Debug, thiserror::Error)]
pub enum ArchiveError {
    /// Not a ZIP file, or a damaged one.
    #[error("not a readable ZIP archive: {detail}")]
    Invalid {
        /// What the ZIP reader objected to.
        detail: String,
    },
    /// It uses a ZIP feature this reader leaves out, such as an exotic compression method.
    #[error("the archive uses an unsupported ZIP feature: {detail}")]
    Unsupported {
        /// Which feature.
        detail: String,
    },
    /// An entry is password protected.
    #[error("`{path}` is encrypted")]
    Encrypted {
        /// The entry.
        path: EntryPath,
    },
    /// More entries than [`crate::Limits::max_entries`].
    #[error("the archive has {count} entries; the limit is {limit}")]
    TooManyEntries {
        /// Entries the archive declares.
        count: usize,
        /// The cap.
        limit: usize,
    },
    /// An entry is over the size cap for what it is, such as metadata.
    #[error("`{name}` is {size} bytes; the limit is {limit}")]
    EntryTooLarge {
        /// The entry's name as stored.
        name: String,
        /// Its decompressed size.
        size: u64,
        /// The cap.
        limit: u64,
    },
    /// All entries together are over [`crate::Limits::max_total_bytes`].
    #[error("the archive unpacks to more than {limit} bytes")]
    TotalTooLarge {
        /// The cap.
        limit: u64,
    },
    /// Something unpacks to far more than it occupies: the mark of a ZIP bomb.
    #[error("the archive unpacks to more than {limit} times its size ({culprit})")]
    ExpansionTooHigh {
        /// The entry's name, or a note that the archive as a whole is at fault.
        culprit: String,
        /// The cap, in decompressed bytes per compressed byte.
        limit: u64,
    },
    /// The names of the entries take more memory than [`crate::Limits::max_held_bytes`].
    #[error("the names in the archive take more than {limit} bytes of memory")]
    NamesTooLong {
        /// The cap.
        limit: usize,
    },
    /// An entry name that would be unsafe, or ambiguous, as a path.
    #[error("unsafe entry name `{name}`: {problem}")]
    UnsafePath {
        /// The name as stored.
        name: String,
        /// What is wrong with it.
        problem: PathProblem,
    },
    /// Two entries with the same name, so which one is meant cannot be known.
    #[error("the archive has two entries named `{path}`")]
    DuplicateEntry {
        /// The shared name.
        path: EntryPath,
    },
    /// No entry has this name.
    #[error("the archive has no entry `{path}`")]
    NotFound {
        /// The missing entry.
        path: EntryPath,
    },
    /// More was read than [`crate::Limits::max_read_bytes`] allows.
    #[error("too much was read from the archive")]
    ReadTooMuch,
    /// An entry's content is damaged, or is not the size the archive declares.
    #[error("`{path}` is damaged: {detail}")]
    Corrupt {
        /// The entry.
        path: EntryPath,
        /// What was wrong.
        detail: String,
    },
    /// The archive itself could not be read.
    #[error("could not read the archive")]
    Read(#[source] io::Error),
    /// The caller's writer failed while an entry was copied into it.
    #[error("could not write the copied entry")]
    Write(#[source] io::Error),
}

impl From<ZipError> for ArchiveError {
    fn from(error: ZipError) -> Self {
        let detail = error.to_string();
        if let ZipError::Io(source) = error {
            return match is_damage(&source) {
                true => Self::Invalid { detail },
                false => Self::Read(source),
            };
        }
        let unsupported = matches!(
            error,
            ZipError::UnsupportedArchive(_) | ZipError::CompressionMethodNotSupported(_)
        );
        match unsupported {
            true => Self::Unsupported { detail },
            false => Self::Invalid { detail },
        }
    }
}

impl ArchiveError {
    /// What went wrong while this entry was read.
    pub(crate) fn of_reading(path: &EntryPath, error: io::Error) -> Self {
        let detail = error.to_string();
        if error.kind() == io::ErrorKind::Unsupported {
            Self::Unsupported { detail }
        } else if is_damage(&error) {
            let path = path.clone();
            Self::Corrupt { path, detail }
        } else {
            Self::Read(error)
        }
    }
}

/// Whether an I/O error says the bytes are bad, as opposed to unavailable.
fn is_damage(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::InvalidData
            | io::ErrorKind::InvalidInput
            | io::ErrorKind::UnexpectedEof
            | io::ErrorKind::Other
    )
}
