//! Pages from an export of Trilium. An import is uploaded and analysed first. Nothing becomes a page before
//! somebody has seen the report and started it.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::words::words;
use crate::{FileName, ImportId, PageId, ParentRef, Person, Timestamp};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Import {
    pub id: ImportId,
    pub file_name: FileName,
    pub created_at: Timestamp,
    /// `null` once that account is deleted.
    pub by: Option<Person>,
    pub status: ImportStatus,
}

/// How far an import is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum ImportStatus {
    Uploading,
    Analysing,
    /// It waits to be started or cancelled. After seven days it is dropped.
    Ready {
        report: ImportReport,
    },
    Running {
        /// The page that everything is put under.
        root_page_id: PageId,
        done: u32,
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
    },
    /// The pages that were made before stay.
    Cancelled {
        /// `null` if it had not been started.
        root_page_id: Option<PageId>,
    },
}

/// Why an import has failed as a whole.
///
/// - `not_a_zip`: the file is no ZIP, or a damaged one.
/// - `not_a_trilium_export`: the ZIP does not have the list of notes that Trilium puts into an export.
/// - `wrong_format`: the notes were exported as Markdown. It has to be HTML.
/// - `too_large`: it has more notes or files, or larger ones, than this server takes.
/// - `unsafe`: it has names that lead out of it, or unpacks to far more than its size.
/// - `interrupted`: the upload broke off.
/// - `no_room`: the workspace has no room for the files.
/// - `internal`: the server is at fault.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum ImportProblem {
    NotAZip,
    NotATriliumExport,
    WrongFormat,
    TooLarge,
    Unsafe,
    Interrupted,
    NoRoom,
    Internal,
}
words!(ImportProblem {
    NotAZip = "not_a_zip",
    NotATriliumExport = "not_a_trilium_export",
    WrongFormat = "wrong_format",
    TooLarge = "too_large",
    Unsafe = "unsafe",
    Interrupted = "interrupted",
    NoRoom = "no_room",
    Internal = "internal",
});

/// What an import would do. Every note of the export is counted once, as `importable` or as `skipped`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ImportReport {
    pub notes_in_export: u32,
    /// Notes that become pages.
    pub importable: u32,
    /// Notes that do not. The items of the import say why.
    pub skipped: u32,
    /// Further places of notes that are in several. Such a note becomes one page, in the first of them.
    pub clones: u32,
    /// Files and pictures that go along.
    pub files: u32,
    /// Files of notes that no page would show.
    pub unlinked_attachments: u32,
    /// Links to something that is not imported. Their text stays.
    pub unresolved_links: u32,
    pub by_type: Vec<TypeCount>,
    /// The 1,000 labels that most pages have, which can become tags.
    pub tags: Vec<TagCandidate>,
    pub warnings: Vec<WarningCount>,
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
    pub name: String,
    /// How many of the pages would have it.
    pub pages: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct WarningCount {
    pub warning: ImportWarning,
    pub count: u32,
}

/// Something that will differ from the original, or was wrong with it.
///
/// The page is empty after `damaged_content`, `missing_file` and `unusable_file`, and has only text, addresses
/// and alternative texts after `markup_too_complex`. After `…_lost`, `unsupported_element`, `unknown_callout`,
/// `custom_task_state`, `nesting_flattened` and `invalid_utf8` the text is there and looks different.
/// `…_as_link` and `formula_as_text` say what something became. What `…_removed`, `missing_image` and
/// `missing_attachment` are about is gone. `parent_not_imported` and `parent_unusable`: the page moves up to the
/// nearest one that is imported. `title_…`, `malformed_…`, `invalid_…` and `shared_file` are about what the
/// export says of a note. `truncated`: there were more kinds of warnings than are counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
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
}

/// What became of the notes of an import, each counted once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ImportOutcome {
    pub imported: u32,
    /// Notes whose page was there already.
    pub existing: u32,
    pub skipped: u32,
    /// Notes whose page is empty, because their content could not be read.
    pub failed: u32,
}

/// Where an import goes, and what comes along.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct StartImport {
    pub parent: ParentRef,
    /// Those `tags` of the report that become tags, by their names.
    pub tags: Vec<String>,
    pub unlinked_attachments: UnlinkedChoice,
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
    pub title: String,
    /// As Trilium calls it.
    pub note_type: String,
    pub state: ImportItemState,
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
    /// Its page is empty, because its content could not be read.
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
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
