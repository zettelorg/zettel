//! An import from its upload to its end.

use serde::{Deserialize, Serialize};
use zettel_api::{
    FileName, Import, ImportId, ImportProblem, PageId, StartImport, TagId, UnlinkedChoice, UserId,
    WorkspaceId,
};

use crate::files::{BlobRef, Stored};
use crate::stub::not_built;
use crate::{Db, DbError, Scope};

/// An archive that is on its way. The size that was announced counts for the workspace already.
#[derive(Debug, Clone)]
pub struct ImportUpload {
    pub import: ImportId,
    pub blob: BlobRef,
    /// More than this must not come.
    pub announced: u64,
}

/// An import that the server has something to do for.
#[derive(Debug, Clone)]
pub struct ImportJob {
    pub workspace: WorkspaceId,
    pub import: ImportId,
    pub archive: BlobRef,
    /// Who started it, and in whose name its pages are made. `None` once that account is deleted.
    pub by: Option<UserId>,
    pub stage: ImportStage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportStage {
    Analysing,
    Running {
        /// The page that everything is put under.
        root: PageId,
        choices: ImportChoices,
    },
}

/// What somebody chose when they started an import, as `imports.choices` keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportChoices {
    pub tags: Vec<ChosenTag>,
    pub unlinked_attachments: UnlinkedChoice,
}

/// A label of the export, and the tag that it becomes. By its id, because the tag may get another name while
/// the import runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChosenTag {
    pub label: String,
    pub tag: TagId,
}

impl Db {
    /// The caller's imports, newest first. An admin gets those of everybody.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn imports(&self, _scope: &Scope) -> Result<Vec<Import>, DbError> {
        not_built()
    }

    /// One of the imports that [`Db::imports`] lists.
    ///
    /// # Errors
    ///
    /// `not_found` for one of somebody else as well, unless the caller is an admin. Otherwise fails if the
    /// query fails.
    pub async fn import(&self, _scope: &Scope, _import: ImportId) -> Result<Import, DbError> {
        not_built()
    }

    /// Makes room for an archive of `announced` bytes.
    ///
    /// # Errors
    ///
    /// [`Constraint::ImportPrepared`](crate::Constraint::ImportPrepared), `payload_too_large` and
    /// `quota_exceeded`. Otherwise fails if a query fails.
    pub async fn begin_import(
        &self,
        _scope: &Scope,
        _name: FileName,
        _announced: u64,
    ) -> Result<ImportUpload, DbError> {
        not_built()
    }

    /// Hands an import over to be analysed, once all of its archive is stored.
    ///
    /// # Errors
    ///
    /// `not_found` if it was cancelled meanwhile. Otherwise fails if a query fails.
    pub async fn finish_import_upload(
        &self,
        _scope: &Scope,
        _upload: ImportUpload,
        _stored: Stored,
    ) -> Result<Import, DbError> {
        not_built()
    }

    /// Starts an import that is ready: makes its root page under the chosen parent and the chosen tags, and
    /// marks as `existing` every note whose page is there from an earlier import, outside of the trash, and
    /// can be edited by the caller. A page that they cannot edit must not be mentioned.
    ///
    /// # Errors
    ///
    /// `not_found` as for [`Db::import`]; `conflict` if it is not ready;
    /// [`Constraint::ImportRunning`](crate::Constraint::ImportRunning); and as for a new page in the parent.
    /// Otherwise fails if a query fails.
    pub async fn start_import(
        &self,
        _scope: &Scope,
        _import: ImportId,
        _start: &StartImport,
    ) -> Result<Import, DbError> {
        not_built()
    }

    /// Cancels an import. The pages that it has made stay. One that is over stays as it is.
    ///
    /// # Errors
    ///
    /// `not_found` as for [`Db::import`]. Otherwise fails if a query fails.
    pub async fn cancel_import(&self, _scope: &Scope, _import: ImportId) -> Result<(), DbError> {
        not_built()
    }

    /// Any import that has to be analysed or goes on running, the oldest first.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn claim_import(&self) -> Result<Option<ImportJob>, DbError> {
        not_built()
    }

    /// Ends an import that cannot go on, and lets go of its archive.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn fail_import(
        &self,
        _job: &ImportJob,
        _problem: ImportProblem,
    ) -> Result<(), DbError> {
        not_built()
    }
}
