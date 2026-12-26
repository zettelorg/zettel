//! Giving a page a new document.

use zettel_collab::{Generation, Position, StartOverReason};
use zettel_doc::engine::Snapshot;

use super::{BodyRef, PageContent, Writer};
use crate::stub::not_built;
use crate::{Db, DbError};

/// The first document of a page, or of a new generation, and what is in it.
#[derive(Debug, Clone)]
pub struct NewBody {
    pub snapshot: Snapshot,
    pub content: PageContent,
}

/// Why a page gets a new document, and which state it takes the place of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Restart {
    /// The room asks for it. `from` is the last entry.
    Room {
        reason: StartOverReason,
        from: Position,
    },
    /// A person recovers a page whose document cannot be read. What is stored of it is kept, its log too.
    Recovery { damaged: Generation },
}

impl Db {
    /// Stores a new document under the next generation, with its projection, and announces it. Returns its
    /// first position, or `None` if the page is not in the state that `restart` names any more.
    ///
    /// # Errors
    ///
    /// Fails if a query fails, or `writer` is not the newest.
    pub async fn start_over(
        &self,
        _writer: &Writer,
        _body: &BodyRef,
        _restart: Restart,
        _new: &NewBody,
    ) -> Result<Option<Position>, DbError> {
        not_built()
    }
}
