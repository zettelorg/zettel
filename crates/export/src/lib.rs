//! Pages as an archive for people and for other programs: a ZIP with a folder for each page that has pages or
//! files, the pages as Markdown or HTML, and beside them the files that Zettel reads back without loss.
//!
//! Nothing here touches a database, the network or the filesystem, and nothing is async: whoever reads the pages
//! hands them in one at a time, and takes the bytes of the ZIP as they are made.
//!
//! 1. A [`Plan`] says where each page goes, from the tree as the reader has it. Every [`EntryPath`] comes from
//!    it, so no page or file can be written outside the archive or onto another.
//! 2. An [`Archive`] takes one [`PageData`] after another, then its threads of comments and the bytes of its
//!    files, and at the end writes the tree, what was left out and the [`Manifest`].
//! 3. [`markdown`] and [`html_page`] are each a function of one [`PageDoc`]. A further format is one more.
//! 4. [`Manifest::read`], [`PageRecord::read_head`] and [`PageRecord::read_pieces`] read the files for Zettel back, by the
//!    types that wrote them: from an archive that somebody has sent, as [`Metered`] within the memory that there is for it.

mod archive;
mod html;
mod html_contents;
mod html_line;
pub mod html_page;
mod index;
pub mod markdown;
mod names;
mod page;
mod paths;
mod plan;
mod read_back;
mod sidecar;
mod zip;

pub use archive::{Archive, ArchiveError, Closing, FilePlace, Head, PageData, Threads};
pub use html::Html;
pub use names::{
    Ending, FILES, FileNamed, Folder, INERT, MAX_BYTES, MAX_PATH, MAX_UNITS, Name, UNTITLED, Used,
};
pub use page::{Below, PageDoc, Target};
pub use paths::EntryPath;
pub use plan::{FilePath, Leaf, Place, Plan};
pub use read_back::{
    DatabasePieces, Metered, PageHead, PageNotRead, PagePieces, PageRoom, PropertyHead,
};
pub use sidecar::{
    Counts, DatabaseRecord, Exported, FileRecord, Format, LeftFile, LeftOut, Manifest, NotRead,
    PageContent, PageRecord, SpaceRecord, ThreadRecord, UnknownVersion, Version, Why,
    WorkspaceRecord,
};
pub use zip::{MOST_RATIO, Pack, Stamp, ZipError, ZipWriter};
