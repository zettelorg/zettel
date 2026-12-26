//! Asking for a new index.

use zettel_api::WorkspaceRole;

use crate::write::retry;
use crate::{Db, DbError, Scope};

impl Db {
    /// Writes down that the caller has the search index of the workspace made anew, for whoever approves what they
    /// do, and so that the same request does it once. The index itself is not in the database.
    ///
    /// # Errors
    ///
    /// `forbidden` below admin. Otherwise fails if a query fails.
    pub async fn ask_for_new_index(&self, scope: &Scope) -> Result<(), DbError> {
        retry(|| self.ask_for_new_index_once(scope)).await
    }

    async fn ask_for_new_index_once(&self, scope: &Scope) -> Result<(), DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.require(WorkspaceRole::Admin)?;
        tx.tell_rebuild();
        tx.commit().await
    }
}
