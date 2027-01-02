//! Pages from an export of Trilium, or of Zettel itself. An import is uploaded and analysed first. Nothing becomes a page
//! before somebody has seen the report and started it.

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::import_warning::ImportWarning;
use crate::lists::a_few;
use crate::parts::wire_list;
use crate::words::words;
use crate::{BlockColor, FileName, ImportId, PageId, ParentRef, Person, TagName, Timestamp};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Import {
    pub id: ImportId,
    pub file: ImportFile,
    pub created_at: Timestamp,
    /// `null` once that account is deleted.
    pub by: Option<Person>,
    pub status: ImportStatus,
}

wire_list! {
    /// Imports, newest first.
    ImportList of Import, after ImportId, at most 100
}

/// What the uploaded file is called, for whoever may know.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum ImportFile {
    Shown {
        name: FileName,
    },
    /// The import is somebody else's. The file is called by the title of what was exported.
    Private,
}

/// How far an import is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum ImportStatus {
    Uploading,
    Analysing,
    /// It waits to be started or cancelled.
    Ready {
        report: ImportReport,
        /// How many of the `importable` notes have a page already that an earlier import has made. It is not in
        /// the trash, and whoever uploaded this export can open it. Those are left as they are, and the import
        /// makes one page for each of the others. Somebody can still delete some of them before it starts: the
        /// outcome says what became of each note.
        existing: u32,
        room: ImportRoom,
        /// An earlier import that looks like one of the same folder. Whoever starts this one says with `earlier_folder` whether
        /// it goes on there. `existing` and `room` are those of the proposal. Only a folder of Markdown or a vault of Obsidian has
        /// it: a program that makes exports gives each note an id, so there nobody has to be asked.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false)]
        #[ts(optional)]
        earlier: Option<EarlierFolder>,
        /// When it is dropped, with its archive, if nobody has started it.
        dropped_at: Timestamp,
    },
    Running {
        /// The page that everything is put under.
        root_page_id: PageId,
        /// How many notes have their page.
        done: u32,
        /// How many notes get one, so the `importable` ones without those whose page is there already.
        total: u32,
    },
    Done {
        root_page_id: PageId,
        report: ImportReport,
        outcome: ImportOutcome,
        at: Timestamp,
    },
    Failed {
        problem: ImportProblem,
        left: ImportLeft,
    },
    Cancelled {
        left: ImportLeft,
    },
}

/// What an import has left behind that did not come to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum ImportLeft {
    /// It was not started, and nothing in the workspace has changed.
    Nothing,
    /// The pages that were made until then stay, and another import of the same export goes on from there.
    Pages {
        /// The page that they are under. Somebody may have deleted it since.
        root_page_id: PageId,
        /// How many notes had got their page.
        made: u32,
        /// How much of the workspace what is kept of the export takes, in MiB, as in the report. 0: nothing is kept.
        record_mib: u32,
    },
}

/// Why an import has failed as a whole.
///
/// - `not_a_zip`: the file is no ZIP, or a damaged one.
/// - `not_an_export`: the ZIP is an export of neither Trilium, Notion nor Zettel.
/// - `not_a_trilium_export`: the list of notes that Trilium puts into an export is damaged, or is something else.
/// - `not_a_zettel_export`: the same for the list that Zettel puts into an export, `zettel/export.json`.
/// - `newer_export`: a later version of Zettel has made the export. This server has to be updated first.
/// - `wrong_format`: no text was exported as HTML, but some in another format, such as Markdown. It has to be HTML.
/// - `unknown_packing`: its list of notes is packed in a way that this server cannot read. Neither program uses any of
///   these, but whoever unpacks an export and packs it again may: ZIP archives are to be packed with Deflate.
/// - `too_large`: it has more notes or files, or larger ones, than this server takes: some 100,000 notes, and fewer
///   if it has little memory for what the export says of them.
/// - `unsafe`: it has names that lead out of it, or unpacks to far more than its size.
/// - `interrupted`: the upload broke off.
/// - `no_room`: the workspace has no room for the files.
/// - `place_lost`: the page that everything goes under is gone or in the trash, or whoever started the import
///   may not write there any more.
/// - `internal`: the server is at fault.
///
/// `no_room` and `place_lost` come only after the start, `internal` at any time, and the others before
/// it, unless somebody changes the limits of the server meanwhile. What
/// was made until then is in [`ImportLeft`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum ImportProblem {
    NotAZip,
    NotAnExport,
    NotATriliumExport,
    NotAZettelExport,
    NewerExport,
    WrongFormat,
    UnknownPacking,
    TooLarge,
    Unsafe,
    Interrupted,
    NoRoom,
    PlaceLost,
    Internal,
}
words!(ImportProblem {
    NotAZip = "not_a_zip",
    NotAnExport = "not_an_export",
    NotATriliumExport = "not_a_trilium_export",
    NotAZettelExport = "not_a_zettel_export",
    NewerExport = "newer_export",
    WrongFormat = "wrong_format",
    UnknownPacking = "unknown_packing",
    TooLarge = "too_large",
    Unsafe = "unsafe",
    Interrupted = "interrupted",
    NoRoom = "no_room",
    PlaceLost = "place_lost",
    Internal = "internal",
});

/// The program that has made an export. The server finds it out by what is in the file.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(rename_all = "snake_case")]
pub enum ImportSource {
    #[default]
    Trilium,
    /// This server or another one.
    Zettel,
    /// A folder with notes in Markdown, of any program.
    Markdown,
    /// One that is a vault of Obsidian.
    Obsidian,
    /// As HTML, or as Markdown with a CSV for each database.
    Notion,
}

/// What an import would do. Every note of the export is counted once, as `importable` or as `skipped`. In an export of
/// Zettel a note is a page, or a space with pages in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ImportReport {
    /// A report of a version that only knew Trilium does not say it.
    #[serde(default)]
    #[schema(required = true)]
    pub source: ImportSource,
    pub notes_in_export: u32,
    /// Notes that become pages.
    pub importable: u32,
    /// Notes that do not.
    pub skipped: u32,
    /// The same by the reason. The items of the import say it of each.
    pub skipped_by: Vec<SkipCount>,
    /// Further places of notes that are in several. Such a note becomes one page, in the first of them.
    pub clones: u32,
    /// Files and pictures that go along.
    pub files: u32,
    /// Files of notes that no page would show. What becomes of them is for whoever starts the import to say.
    pub unlinked_attachments: u32,
    /// Further ones, which are the same bytes as a file that the page of their note does show. Trilium leaves such
    /// copies behind when a picture is pasted again. They are always left out.
    pub copied_attachments: u32,
    /// Links to something that is not imported. Their text stays.
    pub unresolved_links: u32,
    /// Labels with values, relations and what else pages cannot show yet, of the importable notes of Trilium. The server
    /// keeps them with the import, as the export has them, and nobody has to import anything again for them.
    pub kept_attributes: u32,
    /// What the record of the import takes: every note as an export of Trilium describes it, without its content, and what the
    /// warnings about a note are about. It counts
    /// for the workspace until somebody deletes it, and is 0 then. Rounded up.
    pub record_mib: u32,
    pub by_type: Vec<TypeCount>,
    pub labels: ReportedLabels,
    pub warnings: Vec<WarningTotal>,
}

/// Labels without a value, or the tags of an export of Zettel. They can become tags.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum ReportedLabels {
    /// Those that most pages have first: at most 1,000 of an export of Trilium, and every tag of one of Zettel.
    Shown { tags: Vec<TagCandidate> },
    /// The import is somebody else's. What their notes are about is not for an admin to see.
    Private,
}

/// What the files of an import need of the workspace, and what there is, at this moment. An import that does
/// not fit cannot be started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ImportRoom {
    /// Rounded up.
    pub files_mib: u32,
    /// What the files that no page would show need as well, if they come along. Rounded up.
    pub unlinked_files_mib: u32,
    /// Rounded down.
    pub free_mib: u32,
}

/// An import of what can be the same folder of notes, some time ago. The notes of a folder have no ids, so this is a
/// guess, by their paths and by what they say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct EarlierFolder {
    /// The one that most notes agree with.
    pub import_id: ImportId,
    /// When it was uploaded.
    pub at: Timestamp,
    /// What happens if nobody says anything else. `go_on` if nothing in the folder has changed, or if at least three notes and half
    /// of the smaller folder say the same as then.
    pub proposal: EarlierFolderChoice,
    pub go_on: ImportNeeds,
    pub as_new: ImportNeeds,
}

/// What an import finds and takes, by what somebody chooses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ImportNeeds {
    /// How many notes have a page already. Those pages stay as they are.
    pub existing: u32,
    /// How many files, which no note shows, are new in folders whose page is there. They go on a page of their own.
    pub new_files: u32,
    pub room: ImportRoom,
}

/// What an import does if an earlier one looks like the same folder.
///
/// - `go_on`: a note that has a page since then gets no second one. New notes go where they are in the folder, so also below
///   pages that are there, and whoever can open those can open them.
/// - `as_new`: every note gets a new page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum EarlierFolderChoice {
    GoOn,
    AsNew,
}

/// Notes of one type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct TypeCount {
    /// As Trilium calls it, such as `text` or `mindMap`. In an export of Zettel `page`, `database` or `space`.
    pub note_type: String,
    pub importable: u32,
    pub skipped: u32,
}

/// A label without a value, or a tag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct TagCandidate {
    pub name: TagName,
    /// How many of the pages would have it. 0 for a tag that only a filter of a database names.
    pub pages: u32,
    /// The colour that a tag had where it comes from. It has it here as well, unless there is a tag with this name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub color: Option<BlockColor>,
}

/// How many notes are skipped for one reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct SkipCount {
    pub reason: ImportSkip,
    pub notes: u32,
}

/// How often there is a reason for a warning in one note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct WarningCount {
    pub warning: ImportWarning,
    /// Two pictures that are not in the export are two.
    pub count: u32,
}

/// The same for many notes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct WarningTotal {
    pub warning: ImportWarning,
    /// How often, in all of them. One note can have several.
    pub count: u32,
    /// In how many notes. 0 for what is about the export and no single note, such as `unknown_file`.
    pub notes: u32,
}

/// What became of the notes of an import, each counted once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ImportOutcome {
    pub imported: u32,
    /// Notes whose page was there already.
    pub existing: u32,
    pub skipped: u32,
    /// Notes whose content could not become a page. The page is there, with the original as a file if that
    /// could be read.
    pub failed: u32,
    /// What differs on the pages that were made. The report has it for the whole export.
    pub warnings: Vec<WarningTotal>,
}

/// Where an import goes, and what comes along.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct StartImport {
    pub parent: ParentRef,
    /// Those labels of the report that become tags, by their names: at most 5,000.
    #[serde(deserialize_with = "some_labels")]
    pub tags: Vec<TagName>,
    pub unlinked_attachments: UnlinkedChoice,
    /// Whether to go on with the import that the report names as `earlier`. Left out, the proposal there counts. It is only for a
    /// folder of notes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[ts(optional)]
    pub earlier_folder: Option<EarlierFolderChoice>,
}

impl StartImport {
    /// How many labels a report offers, and so how many tags an import makes at most.
    pub const MAX_TAGS: usize = 5000;
}

fn some_labels<'de, D: Deserializer<'de>>(json: D) -> Result<Vec<TagName>, D::Error> {
    a_few(json, 0..=StartImport::MAX_TAGS, "labels")
}

/// What happens to files that no page would show: `append` puts them at the end of the page of their note, and
/// `leave` does not import them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum UnlinkedChoice {
    Append,
    Leave,
}

/// What the warnings of one kind about a note are about. It is there for `link_removed`, `missing_image`, `missing_attachment`,
/// `comment_removed`, `link_unresolved` and `address_as_text`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct WarningDetails {
    pub warning: ImportWarning,
    /// At most 20, each of at most 200 characters. They come out of the file that was imported: show them as text, and never as
    /// something that can be followed.
    pub texts: Vec<WarningText>,
    /// How many of those that `warnings` counts are not among the texts: there were too many, or nothing says what they are about.
    pub more: u32,
}

/// An address, the name of a file or the beginning of a text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct WarningText {
    pub text: String,
    /// How often there is a reason for the warning with this one.
    pub count: u32,
}

/// The place of an item in its import, from 0 on: parents before children, and siblings in their order.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(transparent)]
pub struct ItemOrdinal(pub u32);

/// A note of an export, or a further place of one. A page or a space of an export of Zettel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ImportItem {
    pub ordinal: ItemOrdinal,
    pub note: ImportedNote,
    /// As in [`TypeCount`].
    pub note_type: String,
    pub state: ImportItemState,
    /// What differs from the original on its page.
    pub warnings: Vec<WarningCount>,
}

/// Which note an item is about, for whoever may know.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum ImportedNote {
    Shown {
        title: String,
        /// The title of the note above it at this place; `null` at the top of the export.
        above: Option<String>,
        /// What the warnings are about, as the analysis has found it. Empty once somebody has deleted the record of the import. Of
        /// a very large import only the first few MiB are kept.
        details: Vec<WarningDetails>,
    },
    /// The import is somebody else's. An admin sees that they import something, and not what.
    Private,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum ImportItemState {
    Pending,
    Imported {
        page_id: PageId,
    },
    /// An earlier import made its page, which is still there and which the importer can edit.
    Existing {
        page_id: PageId,
    },
    Skipped {
        reason: ImportSkip,
    },
    /// Its content could not become a page. The page has the original as a file, or is empty if that could
    /// not be read.
    Failed {
        page_id: PageId,
    },
    /// A further place of another item.
    Clone {
        of: ItemOrdinal,
    },
}

/// Which items to list, by the word of their state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum ImportItemFilter {
    Pending,
    Imported,
    Existing,
    Skipped,
    Failed,
    Clone,
}
words!(ImportItemFilter {
    Pending = "pending",
    Imported = "imported",
    Existing = "existing",
    Skipped = "skipped",
    Failed = "failed",
    Clone = "clone",
});

/// Why a note does not become a page.
///
/// - `unsupported_type`: there is nothing here that could hold a note of this type.
/// - `script`: it is a program or a widget for Trilium. Only older versions of this server left these out.
/// - `protected`: the export has only a placeholder for it.
/// - `unsupported_format`: its text was not exported as HTML.
/// - `missing_file`: the export does not have its file, or not the page any more that was to be in it.
/// - `too_large`: its content is larger than this server takes.
/// - `invalid_id`, `duplicate_id`: the export gives it no id of its own.
/// - `clone_without_original`: it is a further place of a note that is not in the export.
/// - `shared_file`: its file is the content of another note.
/// - `unreadable`: what the export says of the page is damaged.
/// - `unsafe_name`: a file in a folder of notes has a name that no path can have.
/// - `unpacks_too_far`: one of those unpacks to more than two hundred times its size in the ZIP. So does a picture of one
///   colour, and so does an attack.
/// - `no_file`: one of those is a link to something else, or a device.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(rename_all = "snake_case")]
pub enum ImportSkip {
    UnsupportedType,
    Script,
    Protected,
    UnsupportedFormat,
    MissingFile,
    TooLarge,
    InvalidId,
    DuplicateId,
    CloneWithoutOriginal,
    SharedFile,
    UnknownPacking,
    Unreadable,
    UnsafeName,
    UnpacksTooFar,
    NoFile,
}
words!(ImportSkip {
    UnsupportedType = "unsupported_type",
    Script = "script",
    Protected = "protected",
    UnsupportedFormat = "unsupported_format",
    MissingFile = "missing_file",
    TooLarge = "too_large",
    InvalidId = "invalid_id",
    DuplicateId = "duplicate_id",
    CloneWithoutOriginal = "clone_without_original",
    SharedFile = "shared_file",
    UnknownPacking = "unknown_packing",
    Unreadable = "unreadable",
    UnsafeName = "unsafe_name",
    UnpacksTooFar = "unpacks_too_far",
    NoFile = "no_file",
});

wire_list! {
    /// The items of an import, in their order.
    ImportItems of ImportItem, after ItemOrdinal, at most 500
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    ImportList::export_all(config)?;
    StartImport::export_all(config)?;
    ImportItemFilter::export_all(config)?;
    ImportItems::export_all(config)
}

#[cfg(test)]
#[path = "import_tests.rs"]
mod tests;
