//! Versions of a page that are kept.

use zettel_api::Block;
use zettel_collab::Position;

use super::{BodyRef, Writer};
use crate::stub::not_built;
use crate::{Db, DbError};

/// Why a version is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevisionCause {
    /// Some time has passed, or everybody has left.
    Auto,
    /// Before the page gets the content of an older version.
    BeforeRestore,
    /// Before a program replaces what is on the page, or pieces of it.
    BeforeReplace,
    /// Before the page gets a new document.
    BeforeRestart,
}

impl RevisionCause {
    pub const ALL: [Self; 4] = [
        Self::Auto,
        Self::BeforeRestore,
        Self::BeforeReplace,
        Self::BeforeRestart,
    ];

    /// Its word in `page_revision.cause`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::BeforeRestore => "before_restore",
            Self::BeforeReplace => "before_replace",
            Self::BeforeRestart => "before_restart",
        }
    }
}

/// A version to keep. Its title is the one the page has now, and its authors are those whose edits came
/// since the version before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewRevision {
    pub at: Position,
    pub cause: RevisionCause,
    pub blocks: Vec<Block>,
}

impl Db {
    /// Keeps a version, unless the newest one is of the same entry.
    ///
    /// # Errors
    ///
    /// Fails if a query fails, or `writer` is not the newest.
    pub async fn capture_revision(
        &self,
        _writer: &Writer,
        _body: &BodyRef,
        _revision: &NewRevision,
    ) -> Result<(), DbError> {
        not_built()
    }
}
