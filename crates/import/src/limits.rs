//! Caps on what an archive may contain. Every one of them is the caller's choice.

/// What an archive may contain before it is refused.
///
/// The archive caps are checked against the central directory before anything is decompressed,
/// and again while bytes come out, because a directory can lie. [`Limits::default`] suits a
/// large personal export; a server should set its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Entries in the archive, directories and symlinks included. An ordinary collection has four for each note.
    pub max_entries: usize,
    /// Decompressed size of any single entry. One over this is left out and reported; it does not
    /// fail the import.
    pub max_entry_bytes: u64,
    /// Decompressed size of all entries together, apart from those left out. This also bounds the
    /// time an analysis can take, because every text in the archive is converted: hostile ones cost
    /// a second or two per 16 MB. The default of 2 GiB leaves room for a large collection of
    /// notes, whose texts are some tens of megabytes, with its pictures and documents.
    pub max_total_bytes: u64,
    /// Decompressed bytes read over the life of an opened archive. An import reads every entry
    /// about twice: once to analyse it and once to store it.
    pub max_read_bytes: u64,
    /// Decompressed bytes per compressed byte, for each entry and for the archive as a whole.
    /// Not applied below [`RATIO_FLOOR_BYTES`], where even a high ratio is harmless.
    pub max_expansion_ratio: u64,
    /// What the texts in an export of Zettel may unpack to that are over [`Limits::max_expansion_ratio`], all of them
    /// together. The releases up to 0.3.0 packed whatever a page said, and a page can say one word a million times. They
    /// are read as streams, within the memory that there is, so only the time that they take has to be bounded.
    pub max_repetitive_bytes: u64,
    /// Size of `!!!meta.json`, whatever [`Limits::max_entry_bytes`] says. It is read as a stream, more than once. The
    /// files for Zettel in its own exports are streams as well, and only [`Limits::max_total_bytes`] bounds them.
    pub max_meta_bytes: u64,
    /// Entries of the note tree, placements of cloned notes and the exporter's own pages included. The
    /// pages of an export of Zettel are bounded by [`Limits::max_held_bytes`] alone.
    pub max_notes: usize,
    /// Memory for the names in the archive and for what the metadata says, about. It bounds what attributes, attachments
    /// and long texts and paths can add up to.
    pub max_held_bytes: usize,
    /// Length of a title, in characters. A longer one is cut, with a warning, so set this to what
    /// the caller can store.
    pub max_title_chars: usize,
    /// Size of one text or code body, which is held in memory while it is converted. A note
    /// over this is skipped and reported; it does not fail the import.
    pub max_body_bytes: u64,
}

/// Decompressed sizes up to this are exempt from [`Limits::max_expansion_ratio`]: a short note
/// that repeats itself compresses extremely well and is not an attack.
pub const RATIO_FLOOR_BYTES: u64 = 1024 * 1024;

const MIB: u64 = 1024 * 1024;

const MAX_EXPANSION_RATIO: u64 = 200;
// Whatever Zettel writes, it reads.
const _: () = assert!(zettel_export::MOST_RATIO < MAX_EXPANSION_RATIO);

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_entries: 500_000,
            max_entry_bytes: 512 * MIB,
            max_total_bytes: 2 * 1024 * MIB,
            max_read_bytes: 8 * 1024 * MIB,
            max_expansion_ratio: MAX_EXPANSION_RATIO,
            max_repetitive_bytes: 4 * 1024 * MIB,
            max_meta_bytes: 256 * MIB,
            max_notes: 120_000,
            max_held_bytes: 128 << 20,
            max_title_chars: 500,
            max_body_bytes: 16 * MIB,
        }
    }
}
