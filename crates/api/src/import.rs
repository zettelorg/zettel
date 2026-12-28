//! Pages from an export of Trilium. An import is uploaded and analysed first. Nothing becomes a page before
//! somebody has seen the report and started it.

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::lists::a_few;
use crate::words::words;
use crate::{FileName, ImportId, PageId, ParentRef, Person, TagName, Timestamp};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Import {
    pub id: ImportId,
    pub file: ImportFile,
    pub created_at: Timestamp,
    /// `null` once that account is deleted.
    pub by: Option<Person>,
    pub status: ImportStatus,
}

/// What the uploaded file is called, for whoever may know.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum ImportFile {
    Shown {
        name: FileName,
    },
    /// The import is somebody else's. Trilium calls the file by the title of the note that was exported.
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
    },
}

/// Why an import has failed as a whole.
///
/// - `not_a_zip`: the file is no ZIP, or a damaged one.
/// - `not_a_trilium_export`: the ZIP does not have the list of notes that Trilium puts into an export.
/// - `wrong_format`: no text was exported as HTML, but some in another format, such as Markdown. It has to be HTML.
/// - `unknown_packing`: its list of notes is packed in a way that this server cannot read. Trilium uses none of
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
    NotATriliumExport,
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
    NotATriliumExport = "not_a_trilium_export",
    WrongFormat = "wrong_format",
    UnknownPacking = "unknown_packing",
    TooLarge = "too_large",
    Unsafe = "unsafe",
    Interrupted = "interrupted",
    NoRoom = "no_room",
    PlaceLost = "place_lost",
    Internal = "internal",
});

/// What an import would do. Every note of the export is counted once, as `importable` or as `skipped`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ImportReport {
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
    /// Labels with values, relations and what else pages cannot show yet, of the importable notes. The server
    /// keeps them with the import, as the export has them, and nobody has to import anything again for them.
    pub kept_attributes: u32,
    /// What the record of the import takes: every note as the export describes it, without its content. It counts
    /// for the workspace until somebody deletes it, and is 0 then. Rounded up.
    pub record_mib: u32,
    pub by_type: Vec<TypeCount>,
    pub labels: ReportedLabels,
    pub warnings: Vec<WarningTotal>,
}

/// Labels without a value, which can become tags.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum ReportedLabels {
    /// The 1,000 that most pages have, and those first.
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

/// Notes of one type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct TypeCount {
    /// As Trilium calls it, such as `text` or `mindMap`.
    pub note_type: String,
    pub importable: u32,
    pub skipped: u32,
}

/// A label without a value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct TagCandidate {
    pub name: TagName,
    /// How many of the pages would have it.
    pub pages: u32,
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

/// Something that will differ from the original, or was wrong with it.
///
/// The page is empty after `damaged_content`, `missing_file` and `unusable_file`, and has only text, addresses
/// and alternative texts after `markup_too_complex`. After `…_lost`, `unsupported_element`, `unknown_callout`,
/// `custom_task_state`, `nesting_flattened` and `invalid_utf8` the text is there and looks different.
/// `…_as_link` and `formula_as_text` say what something became. What `…_removed`, `missing_image` and
/// `missing_attachment` are about is gone. `parent_not_imported` and `parent_unusable`: the page moves up to the
/// nearest one that is imported. `nested_too_deep`: the note is more than 62 levels down, so its page is beside
/// those of the 62nd. `title_…`, `malformed_…`, `invalid_…` and `shared_file` are about what the
/// export says of a note. `truncated`: there were more kinds of warnings than are counted.
///
/// The others are about what a page here cannot hold or the export has no place for. `heading_level_lost`: a
/// heading below the third level is one of that. `color_changed`: a colour is the nearest there is.
/// `merged_cells`: the content is in the first of them. `cell_flattened`: a list or the like in a cell is lines
/// of text, and its pictures follow the table. `remote_image_as_link`: a picture on the web is a link, because
/// loading it would tell its server who reads. `address_as_text`: an address that no link can have here stands
/// behind the text. `diagram_as_code`: a Mermaid diagram is its source, and is not drawn. `search_as_text`: of a saved
/// search there is what it asks for. `web_view_as_link` and `rendered_note_as_link`: what the note showed is behind a
/// link. `drawing_as_text`: of a drawing, a mind map or a spreadsheet there are the words that could be found, and the
/// original as a file. `link_unresolved`: a link leads to a note that is not imported, and is text. On a page that was
/// there before it is still a link, to a page that never came or that the importer cannot open.
/// `continued_on_subpages`: the note has more blocks than a page can have, and goes on in pages below its own;
/// the count is how many. `page_too_large`: the page has the original as a file, because its text
/// does not fit, or takes more memory than the server has for it. `files_left_out`: a
/// page has at most 2,000 files, none of them larger than this server takes, and the names of the others. `tags_left_out`: a page has at most 100 tags.
/// `prefix_left_out`: the text that stood before a title in the tree. `attachment_without_content`,
/// `unusable_entry` and `unknown_file`: files that the export does not have, that could not be read from it, or
/// that belong to no note. `damaged_file`: its content turned out to be damaged, and the page has its name.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(rename_all = "snake_case")]
pub enum ImportWarning {
    MalformedEntry,
    MalformedChildren,
    MalformedAttributes,
    MalformedAttachments,
    TitleShortened,
    TitleCleaned,
    InvalidMimeType,
    SharedFile,
    InvalidFileName,
    UnusableFile,
    MissingFile,
    ParentNotImported,
    ParentUnusable,
    NestedTooDeep,
    CollectionLayoutLost,
    DamagedContent,
    InvalidUtf8,
    MarkupTooComplex,
    NestingFlattened,
    UnsupportedElement,
    FormattingLost,
    LayoutLost,
    ActiveContentRemoved,
    CommentRemoved,
    UnknownCallout,
    CustomTaskState,
    FormulaAsText,
    DiagramAsCode,
    SearchAsText,
    WebViewAsLink,
    RenderedNoteAsLink,
    DrawingAsText,
    IncludedNoteAsLink,
    EmbedAsLink,
    NoteImageAsLink,
    MissingImage,
    DrawingRemoved,
    EmbeddedDataRemoved,
    MissingAttachment,
    CheckboxLost,
    LinkRemoved,
    AnchorLost,
    Truncated,
    HeadingLevelLost,
    ColorChanged,
    MergedCells,
    CellFlattened,
    RemoteImageAsLink,
    AddressAsText,
    LinkUnresolved,
    ContinuedOnSubpages,
    PageTooLarge,
    FilesLeftOut,
    TagsLeftOut,
    PrefixLeftOut,
    AttachmentWithoutContent,
    UnusableEntry,
    UnknownFile,
    DamagedFile,
}
words!(ImportWarning {
    MalformedEntry = "malformed_entry",
    MalformedChildren = "malformed_children",
    MalformedAttributes = "malformed_attributes",
    MalformedAttachments = "malformed_attachments",
    TitleShortened = "title_shortened",
    TitleCleaned = "title_cleaned",
    InvalidMimeType = "invalid_mime_type",
    SharedFile = "shared_file",
    InvalidFileName = "invalid_file_name",
    UnusableFile = "unusable_file",
    MissingFile = "missing_file",
    ParentNotImported = "parent_not_imported",
    ParentUnusable = "parent_unusable",
    NestedTooDeep = "nested_too_deep",
    CollectionLayoutLost = "collection_layout_lost",
    DamagedContent = "damaged_content",
    InvalidUtf8 = "invalid_utf8",
    MarkupTooComplex = "markup_too_complex",
    NestingFlattened = "nesting_flattened",
    UnsupportedElement = "unsupported_element",
    FormattingLost = "formatting_lost",
    LayoutLost = "layout_lost",
    ActiveContentRemoved = "active_content_removed",
    CommentRemoved = "comment_removed",
    UnknownCallout = "unknown_callout",
    CustomTaskState = "custom_task_state",
    FormulaAsText = "formula_as_text",
    DiagramAsCode = "diagram_as_code",
    SearchAsText = "search_as_text",
    WebViewAsLink = "web_view_as_link",
    RenderedNoteAsLink = "rendered_note_as_link",
    DrawingAsText = "drawing_as_text",
    IncludedNoteAsLink = "included_note_as_link",
    EmbedAsLink = "embed_as_link",
    NoteImageAsLink = "note_image_as_link",
    MissingImage = "missing_image",
    DrawingRemoved = "drawing_removed",
    EmbeddedDataRemoved = "embedded_data_removed",
    MissingAttachment = "missing_attachment",
    CheckboxLost = "checkbox_lost",
    LinkRemoved = "link_removed",
    AnchorLost = "anchor_lost",
    Truncated = "truncated",
    HeadingLevelLost = "heading_level_lost",
    ColorChanged = "color_changed",
    MergedCells = "merged_cells",
    CellFlattened = "cell_flattened",
    RemoteImageAsLink = "remote_image_as_link",
    AddressAsText = "address_as_text",
    LinkUnresolved = "link_unresolved",
    ContinuedOnSubpages = "continued_on_subpages",
    PageTooLarge = "page_too_large",
    FilesLeftOut = "files_left_out",
    TagsLeftOut = "tags_left_out",
    PrefixLeftOut = "prefix_left_out",
    AttachmentWithoutContent = "attachment_without_content",
    UnusableEntry = "unusable_entry",
    UnknownFile = "unknown_file",
    DamagedFile = "damaged_file",
});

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
    /// Those labels of the report that become tags, by their names: at most 1,000.
    #[serde(deserialize_with = "some_labels")]
    pub tags: Vec<TagName>,
    pub unlinked_attachments: UnlinkedChoice,
}

impl StartImport {
    /// How many labels a report offers, and so how many tags an import makes at most.
    pub const MAX_TAGS: usize = 1000;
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

/// The place of an item in its import, from 0 on: parents before children, and siblings in their order.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(transparent)]
pub struct ItemOrdinal(pub u32);

/// A note of an export, or a further place of one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ImportItem {
    pub ordinal: ItemOrdinal,
    pub note: ImportedNote,
    /// As Trilium calls it.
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
/// - `script`: it is a program or a widget for Trilium.
/// - `protected`: the export has only a placeholder for it.
/// - `unsupported_format`: its text was not exported as HTML.
/// - `missing_file`: the export does not have its file.
/// - `too_large`: its content is larger than this server takes.
/// - `invalid_id`, `duplicate_id`: the export gives it no id of its own.
/// - `clone_without_original`: it is a further place of a note that is not in the export.
/// - `shared_file`: its file is the content of another note.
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
});

/// Up to 500 items of an import, in their order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ImportItems {
    pub items: Vec<ImportItem>,
    /// The last ordinal of this part, to ask for the next one with; `null` on the last part.
    pub next: Option<ItemOrdinal>,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    Import::export_all(config)?;
    StartImport::export_all(config)?;
    ImportItemFilter::export_all(config)?;
    ImportItems::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_state_is_named_beside_what_belongs_to_it() {
        let page_id = PageId::generate();
        for (state, written) in [
            (ImportItemState::Pending, json!({ "is": "pending" })),
            (
                ImportItemState::Imported { page_id },
                json!({ "is": "imported", "page_id": page_id }),
            ),
            (
                ImportItemState::Skipped {
                    reason: ImportSkip::Script,
                },
                json!({ "is": "skipped", "reason": "script" }),
            ),
            (
                ImportItemState::Clone { of: ItemOrdinal(3) },
                json!({ "is": "clone", "of": 3 }),
            ),
        ] {
            assert_eq!(serde_json::to_value(state).unwrap(), written);
            let read: ImportItemState = serde_json::from_value(written.clone()).unwrap();
            assert_eq!(read, state);
            // Whoever wants to see only these asks with the same word.
            let word = written["is"].as_str().unwrap();
            assert!(ImportItemFilter::try_from(word).is_ok(), "{word}");
        }
    }
}
