//! Imports of pages from other programs.
//!
//! An import is stored with its archive and one item for each note before anything is made of it, and the
//! state of an item is written in the transaction that makes its page. So a server that stops in the middle
//! goes on where it was.
//!
//! ```text
//! upload.rs ──▶ analysis.rs ──▶ start.rs ──▶ pages.rs ──▶ links.rs ──▶ over.rs
//! ```
//!
//! Everything from the analysis on is done in steps, and after each the next import has its turn: see
//! [`Db::claim_import`](crate::Db::claim_import).
//!
//! `existing.rs` says which notes have a page already, and with which earlier import one goes on.
//! `list.rs` is what people see of it, and `job.rs` how a server finds what it has to do.
//!
//! **An admin sees that somebody imports something, and never what.** What an import is about is only for
//! whoever made it, because its pages may be where the admin cannot look.
//!
//! Imports belong to people at a browser: no API token gets at them.

mod analysis;
mod earlier;
mod existing;
mod job;
mod links;
mod list;
mod over;
mod pages;
mod past;
mod properties;
mod record;
mod start;
mod upload;

use sqlx::postgres::PgQueryResult;
use zettel_api::ApiErrorCode;

use crate::Refusal;

pub use crate::comments::{ImportedComment, ImportedThread, ResolvedBy};
pub use analysis::{NewItem, NewItemState, NoteDetails, ReadNote, UnreadNote};
pub use job::{
    ChosenTag, ImportArchive, ImportChoices, ImportJob, ImportPlaces, ImportStage, MOST_TRIES,
    NotePlace, PendingNote,
};
pub use pages::{ImportedFile, ImportedPage, PageOutcome, PageText};
pub use past::{PageTimes, PastTime};
pub use properties::{
    ImportedCell, ImportedColumn, ImportedDatabase, ImportedGroup, ImportedOption,
    ImportedProperties, ImportedProperty, ImportedValue, ImportedView, Need, Origin, ValueOf,
};
pub(crate) use record::give_up_imports;
pub use upload::ImportUpload;

pub use crate::properties::MOST_OPTIONS;

/// Whether an import still goes on when something was to be stored for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum Progress {
    Stored,
    /// It was cancelled, or its workspace is gone. Nothing was stored, and there is nothing more to do.
    Over,
}

impl Progress {
    /// Of a statement that changes the row of the import, if it still goes on.
    fn of(changed: PgQueryResult) -> Self {
        match changed.rows_affected() {
            0 => Self::Over,
            _one => Self::Stored,
        }
    }
}

impl Refusal {
    /// For an import that does not exist, and for one of somebody else, unless the caller is an admin.
    pub const NO_IMPORT: Self = Self::new(ApiErrorCode::NotFound, "no such import");

    /// For an admin, who can see and cancel the imports of others.
    pub const NOT_YOUR_IMPORT: Self = Self::new(
        ApiErrorCode::NotYourImport,
        "only whoever uploaded an import can start it",
    );

    pub const IMPORT_NOT_READY: Self =
        Self::new(ApiErrorCode::Conflict, "this import is not ready to start");

    pub const NO_SUCH_LABEL: Self = Self::new(
        ApiErrorCode::BadRequest,
        "the report has no such label to make a tag of",
    )
    .in_field("tags");

    pub const NO_FOLDER: Self = Self::new(
        ApiErrorCode::BadRequest,
        "only an import of a folder of notes can go on with an earlier one or be a new one: leave it out",
    )
    .in_field("earlier_folder");

    pub const NO_EARLIER_FOLDER: Self = Self::new(
        ApiErrorCode::BadRequest,
        "no earlier import looks like this folder: leave it out, or say `as_new`",
    )
    .in_field("earlier_folder");

    pub const NO_ROOM_FOR_IMPORT: Self = Self::new(
        ApiErrorCode::QuotaExceeded,
        "this workspace has no room for the files of this import",
    );

    /// For an import that goes on without the person in whose name it does.
    pub(crate) const IMPORTER_GONE: Self = Self::new(
        ApiErrorCode::Forbidden,
        "whoever started this import is not a member any more",
    );
}
