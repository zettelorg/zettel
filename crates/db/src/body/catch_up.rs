//! The log, for a browser that comes back.

use zettel_api::BodyPoint;
use zettel_collab::{Generation, LogEntry, LogSeq, LogView, StoredUpdate};

use super::BodyRef;
use crate::stub::not_built;
use crate::{Db, DbError};

/// One part of the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogPage {
    /// The next entries, without a gap, up to 1,000 or 1 MiB of them.
    Entries {
        updates: Vec<StoredUpdate>,
        /// The last of them, for the point that the browser holds afterwards.
        last: LogEntry,
    },
    /// Nothing was stored after that entry.
    End,
    /// The entry after that one was cleaned away: only the document helps.
    Hole,
}

impl Db {
    /// What the database has around the entry that `point` names, read in one statement.
    /// [`LogView::catch_up`] decides by it. `None` if the page was never opened, or is gone.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn log_view(
        &self,
        _body: &BodyRef,
        _point: &BodyPoint,
    ) -> Result<Option<LogView>, DbError> {
        not_built()
    }

    /// The entries after `after`, each as its author sent it.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn log_after(
        &self,
        _body: &BodyRef,
        _generation: Generation,
        _after: LogSeq,
    ) -> Result<LogPage, DbError> {
        not_built()
    }
}
