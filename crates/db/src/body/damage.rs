//! Bodies that cannot be read any more.

use zettel_api::LastGoodBody;
use zettel_collab::Generation;

use super::{BodyRef, Writer};
use crate::stub::not_built;
use crate::{Db, DbError};

/// What is wrong with a stored body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Damage {
    /// The snapshot is not the one that was stored.
    Checksum,
    /// An entry of the log is missing.
    Gap,
    /// The engine cannot read the snapshot, or can make none.
    Snapshot,
    /// The engine cannot read an entry of the log.
    Log,
    /// It was written by a newer version of the server.
    Schema,
}

impl Damage {
    pub const ALL: [Self; 5] = [
        Self::Checksum,
        Self::Gap,
        Self::Snapshot,
        Self::Log,
        Self::Schema,
    ];

    /// Its word in `page_doc.damage`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Checksum => "checksum",
            Self::Gap => "gap",
            Self::Snapshot => "snapshot",
            Self::Log => "log",
            Self::Schema => "schema",
        }
    }
}

/// A page whose body cannot be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DamagedBody {
    /// Which of its documents it is, to start over from exactly this one.
    pub generation: Generation,
    pub damage: Damage,
}

impl Db {
    /// Stores that a body cannot be read. Nothing of it is changed or deleted. `false`: the page has another
    /// document by now.
    ///
    /// # Errors
    ///
    /// Fails if a query fails, or `writer` is not the newest.
    pub async fn mark_damaged(
        &self,
        _writer: &Writer,
        _body: &BodyRef,
        _damaged: DamagedBody,
    ) -> Result<bool, DbError> {
        not_built()
    }

    /// The newest content of a page that can still be read: the projection or the newest revision, whichever
    /// is of the later generation and entry. `None` if there is neither.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn last_good(&self, _body: &BodyRef) -> Result<Option<LastGoodBody>, DbError> {
        not_built()
    }
}
