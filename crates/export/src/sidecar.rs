//! The files for Zettel in an archive: all that Markdown and HTML cannot say, so that an export can be read back
//! without loss. Whoever writes them and whoever reads them have these types, and no others.
//!
//! - `zettel/pages/<page id>.json` is a [`PageRecord`], one for each page.
//! - `zettel/export.json` is the [`Manifest`]. It is the last entry: an archive without it is not whole.
//!
//! `docs/export.md` describes the format for other programs.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use zettel_api::{
    Block, Comment, Editor, ExportFormat, FileId, FileName, Icon, IdText, OtherName, PageId,
    PageProperty, PageTitle, Person, Placement, Position, Property, PropertyId, PropertyKind,
    PropertyRef, SpaceId, SpaceKind, SpaceName, StoredFile, Tag, TagId, ThreadAnchor, ThreadId,
    ThreadStatus, Timestamp, UserId, View, WorkspaceId, WorkspaceName,
};
use zettel_doc::schema::DOC_SCHEMA_VERSION;

/// What the format is called. A file that says anything else is not ours.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Format {
    #[default]
    #[serde(rename = "zettel-export")]
    ZettelExport,
}

/// The versions of the format that this program writes or reads. A change that an older reader would get
/// wrong is a new one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub enum Version {
    #[default]
    One,
}

/// A version that this program does not know.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("version {0} of the format is not one that this version of Zettel reads")]
pub struct UnknownVersion(u32);

impl TryFrom<u32> for Version {
    type Error = UnknownVersion;

    fn try_from(number: u32) -> Result<Self, Self::Error> {
        match number {
            1 => Ok(Self::One),
            other => Err(UnknownVersion(other)),
        }
    }
}

impl From<Version> for u32 {
    fn from(version: Version) -> Self {
        match version {
            Version::One => 1,
        }
    }
}

/// What was exported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum Exported {
    /// Every page of the workspace that the reader can open.
    Workspace,
    /// Those of one space.
    Space { space_id: SpaceId },
    /// One page and what is below it.
    Page { page_id: PageId },
}

/// `zettel/export.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub format: Format,
    pub version: Version,
    /// Of the blocks in the files of the pages.
    pub doc_schema_version: u32,
    /// The version of the server that wrote the archive.
    pub app_version: String,
    pub exported_at: Timestamp,
    /// What the pages are written as, next to their files for Zettel.
    pub content: ExportFormat,
    pub exported: Exported,
    pub workspace: WorkspaceRecord,
    /// The spaces that the reader could open.
    pub spaces: Vec<SpaceRecord>,
    /// The tags that the pages have, and those that the filters of a database name.
    pub tags: Vec<Tag>,
    /// The people that the pages name, as far as the reader could know them.
    pub people: Vec<Person>,
    pub counts: Counts,
    /// What was to be in the archive and is not.
    pub left_out: Vec<LeftOut>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceRecord {
    pub id: WorkspaceId,
    pub name: WorkspaceName,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceRecord {
    pub id: SpaceId,
    pub kind: SpaceKind,
    pub name: SpaceName,
    pub icon: Option<Icon>,
    pub position: Position,
    /// Its folder at the top of the archive, if it has one.
    pub folder: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    pub pages: u64,
    pub files: u64,
    pub file_bytes: u64,
}

/// Why something is not in the archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// The page was deleted, or closed to the reader, while the export ran.
    Gone,
    /// The content of the page could not be read. What else is known of it is in its file for Zettel.
    Damaged,
    /// The page is too large for Markdown. Its blocks are in its file for Zettel.
    TooLarge,
    /// A file of the page was to be in the archive, and its bytes were not there any more when its turn came.
    FileLost,
}

/// One thing that is missing. It never names what the reader could not open before the export began.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftOut {
    pub why: Why,
    pub page_id: PageId,
    /// The title that the reader's tree had.
    pub title: String,
    /// Where the page is, or would be.
    pub path: String,
    /// The file, if it is about one.
    pub file: Option<LeftFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftFile {
    pub id: FileId,
    pub name: FileName,
}

/// `zettel/pages/<page id>.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageRecord {
    pub id: PageId,
    /// Of the Markdown or HTML of the page.
    pub path: String,
    /// `null` if the reader could not open the space.
    pub space_id: Option<SpaceId>,
    /// `null` at the top of a space, and when the reader may not see the page above.
    pub parent_id: Option<PageId>,
    pub placement: Placement,
    pub position: Option<Position>,
    pub title: PageTitle,
    pub other_names: Vec<OtherName>,
    pub icon: Option<Icon>,
    pub tags: Vec<TagId>,
    pub created_at: Timestamp,
    /// `null` once that account is deleted.
    pub created_by: Option<UserId>,
    pub updated_at: Timestamp,
    /// Who edited it last, and through what, as the tree of the API says it to this reader. `null` if nobody
    /// knows, or that account is gone.
    pub edited_by: Option<Editor>,
    pub files: Vec<FileRecord>,
    /// What the page has of its properties, as the API says it to this reader: of a row, every column of its database. A
    /// file without it is of a server that knew none, up to 0.3.0.
    #[serde(default)]
    pub properties: Vec<PageProperty>,
    /// What the page is made of, if it is a database. Its rows are the pages whose parent it is.
    #[serde(default)]
    pub database: Option<DatabaseRecord>,
    pub content: PageContent,
    /// The threads of comments on the page, as far as the reader could read them: open and resolved ones
    /// together, oldest first. It is the last field, because a page with many is written thread by thread.
    /// This server writes it for every page, also an empty one. A file without it is of a server that exported
    /// no comments, which says nothing about those of its page (0.1.0 and 0.1.1 had comments and wrote none:
    /// `app_version` of the manifest says who wrote). It is read as a page with no threads in it.
    #[serde(default)]
    pub threads: Vec<ThreadRecord>,
}

/// The columns and the views of a database, as the API says them to this reader. It names no property that was deleted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatabaseRecord {
    pub columns: Vec<Property>,
    pub views: Vec<View>,
}

impl DatabaseRecord {
    /// The tags that the filters of its views name, by their ids. Nothing else says what they are called.
    #[must_use]
    pub fn tags_in_filters(&self) -> BTreeSet<TagId> {
        let columns = self.columns.iter();
        let columns = columns.filter(|column| column.kind == PropertyKind::Tags);
        let columns: Vec<PropertyId> = columns.map(|column| column.id).collect();
        let tests = self.views.iter().flat_map(|view| {
            let inside = view.filter_groups.iter().flat_map(|group| &group.filters);
            view.filters.iter().chain(inside)
        });
        let tests = tests.filter(|test| {
            let property = test.property.as_ref().and_then(PropertyRef::id);
            property.is_some_and(|id| columns.contains(&id))
        });
        let words = tests.filter_map(|test| test.value.as_ref()?.listed());
        let ids = words.flatten().filter_map(|word| IdText::Id.read(word));
        ids.map(TagId).collect()
    }
}

/// A thread of comments on a page: what the API says of it to this reader, with all of its comments. Where the
/// words are that it is about is in the blocks of the page, by the id of the thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadRecord {
    pub id: ThreadId,
    pub anchor: ThreadAnchor,
    pub status: ThreadStatus,
    /// Oldest first. The first is the one that the thread began with.
    pub comments: Vec<Comment>,
}

/// A file of a page whose bytes are in the archive: what the API says of it, and where it is. `name` is its
/// own name. The one in `path` is another where two would be alike, or where a browser would run the file from
/// a disk: `.txt` comes after its ending then.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRecord {
    #[serde(flatten)]
    pub file: StoredFile,
    pub path: String,
}

/// What is on a page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PageContent {
    /// The blocks as the API gives them: ids, colours, widths, where comments are, merged cells.
    Whole { blocks: Vec<Block> },
    /// It could not be read when the export was made.
    Damaged,
}

/// Why a file for Zettel cannot be read.
#[derive(Debug, thiserror::Error)]
#[error("this is not a file of a Zettel export that this version reads")]
pub struct NotRead(#[from] serde_json::Error);

/// What a manifest of any version of the format says of itself.
#[derive(Debug, Clone, Copy, Deserialize)]
pub(crate) struct Versions {
    #[serde(rename = "format")]
    _format: Format,
    version: u32,
    #[serde(default)]
    doc_schema_version: u32,
}

impl Versions {
    pub(crate) fn is_newer(self) -> bool {
        self.version > Version::default().into() || self.doc_schema_version > DOC_SCHEMA_VERSION
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::{Metered, PageNotRead, PageRoom};

    const PLENTY: PageRoom = PageRoom::of(1 << 20);

    fn read(mut json: &[u8]) -> Result<Manifest, PageNotRead> {
        Manifest::read(Metered::new(&mut json, PLENTY)).map(|(manifest, _held)| manifest)
    }

    fn is_newer(mut json: &[u8]) -> bool {
        Manifest::is_newer(Metered::new(&mut json, PLENTY))
    }

    fn manifest() -> Value {
        json!({
            "format": "zettel-export",
            "version": 1,
            "doc_schema_version": 3,
            "app_version": "0.0.0",
            "exported_at": "2026-12-27T10:00:00.000000Z",
            "content": "markdown",
            "exported": { "what": "space", "space_id": "0190b2f0-7c3a-7e4b-9a51-0242ac120002" },
            "workspace": { "id": "0190b2f0-7c3a-7e4b-9a51-0242ac120001", "name": "Family" },
            "spaces": [],
            "tags": [],
            "people": [],
            "counts": { "pages": 0, "files": 0, "file_bytes": 0 },
            "left_out": [],
        })
    }

    #[test]
    fn a_manifest_is_read_as_it_was_written() {
        let written = serde_json::to_vec(&manifest()).unwrap();
        let read = read(&written).unwrap();
        assert_eq!(serde_json::to_value(&read).unwrap(), manifest());
    }

    #[test]
    fn another_format_or_a_later_version_is_not_read() {
        for (field, value) in [
            ("format", json!("trilium-export")),
            ("version", json!(2)),
            ("version", json!("1")),
            ("content", json!("pdf")),
        ] {
            let mut other = manifest();
            other[field] = value;
            let written = serde_json::to_vec(&other).unwrap();
            assert!(read(&written).is_err(), "{field}");
        }
    }

    #[test]
    fn a_manifest_of_a_later_version_says_so() {
        for (field, value, expected) in [
            ("version", json!(1), false),
            ("version", json!(2), true),
            ("doc_schema_version", json!(DOC_SCHEMA_VERSION), false),
            ("doc_schema_version", json!(DOC_SCHEMA_VERSION + 1), true),
            ("format", json!("another"), false),
        ] {
            let mut other = manifest();
            other[field] = value;
            let written = serde_json::to_vec(&other).unwrap();
            assert_eq!(is_newer(&written), expected, "{field}");
        }
        assert!(!is_newer(b"[]"));
    }
}
