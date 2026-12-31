//! What an archive may contain, and what it means when the parser refuses one.

use zettel_api::ImportProblem;
use zettel_api::PageTitle;
use zettel_import::{ArchiveError, ImportError, Limits, MetaError, ZettelError};

const MIB: u64 = 1 << 20;

/// All that an archive unpacks to, which is several times the largest that a server takes as a rule. The files of it
/// have to have room in the workspace as well.
const MOST_UNPACKED: u64 = 32 * 1024 * MIB;

/// The most memory for the list of the files and what the metadata says, on a server that has so much: see
/// [`Purse::most_held`](super::memory::Purse::most_held).
pub(super) const MOST_HELD: usize = 768 << 20;

/// The limits for a server on which files may have `max_file_bytes`, with so much memory for the export itself.
pub(super) fn limits(max_file_bytes: u64, held: usize) -> Limits {
    Limits {
        // What is held of each bounds them. An export of Zettel can have half a million pages.
        max_entries: 4_000_000,
        max_held_bytes: held,
        max_entry_bytes: max_file_bytes,
        max_total_bytes: MOST_UNPACKED,
        // Texts are read twice, files each time that their page has to be made again, and the list of the notes some
        // times for each server that goes on with the import.
        max_read_bytes: 5 * MOST_UNPACKED,
        max_title_chars: PageTitle::MAX_CHARS,
        ..Limits::default()
    }
}

/// The same for an archive of this size. Pictures and films are packed already, so one that is larger than most has as much
/// in it, and an admin has said that so much may be uploaded.
pub(super) fn for_size(limits: Limits, bytes: u64) -> Limits {
    let total = limits.max_total_bytes.max(bytes.saturating_mul(4));
    Limits {
        max_total_bytes: total,
        max_read_bytes: total.saturating_mul(5),
        ..limits
    }
}

/// Why the import has failed. A problem with the database is none of these: see
/// [`Trouble`](super::reader::Trouble).
pub(super) fn problem(error: &ImportError) -> ImportProblem {
    match error {
        ImportError::Archive(error) => archive_problem(error),
        ImportError::NotAnExport => ImportProblem::NotAnExport,
        ImportError::Zettel(ZettelError::NotRead) => ImportProblem::NotAZettelExport,
        ImportError::Zettel(ZettelError::Newer) => ImportProblem::NewerExport,
        ImportError::MissingMeta => ImportProblem::NotATriliumExport,
        ImportError::Meta(
            MetaError::InvalidJson { .. }
            | MetaError::NotAnExport
            | MetaError::UnsupportedVersion { .. },
        ) => ImportProblem::NotATriliumExport,
        ImportError::Meta(
            MetaError::TooDeep { .. } | MetaError::TooManyNotes { .. } | MetaError::TooManyDetails,
        ) => ImportProblem::TooLarge,
        // Nobody asks for one of these without looking first.
        ImportError::NoRoom { .. }
        | ImportError::UnknownNote { .. }
        | ImportError::NotImportable { .. } => ImportProblem::Internal,
    }
}

/// Whether more memory for the export itself would help.
pub(super) fn holds_too_much(error: &ImportError) -> bool {
    matches!(
        error,
        ImportError::Meta(MetaError::TooManyDetails)
            | ImportError::Archive(ArchiveError::NamesTooLong { .. })
    )
}

fn archive_problem(error: &ArchiveError) -> ImportProblem {
    match error {
        // The archive has been opened by then, so it is its list of notes that is packed in an unknown way.
        ArchiveError::Unsupported { .. } => ImportProblem::UnknownPacking,
        ArchiveError::Invalid { .. }
        | ArchiveError::NotFound { .. }
        | ArchiveError::Corrupt { .. } => ImportProblem::NotAZip,
        // No program encrypts its exports.
        ArchiveError::Encrypted { .. } => ImportProblem::NotAnExport,
        ArchiveError::TooManyEntries { .. }
        | ArchiveError::NamesTooLong { .. }
        | ArchiveError::EntryTooLarge { .. }
        | ArchiveError::TotalTooLarge { .. }
        | ArchiveError::ReadTooMuch => ImportProblem::TooLarge,
        ArchiveError::ExpansionTooHigh { .. }
        | ArchiveError::UnsafePath { .. }
        | ArchiveError::DuplicateEntry { .. } => ImportProblem::Unsafe,
        ArchiveError::Read(_) | ArchiveError::Write(_) => ImportProblem::Internal,
    }
}
