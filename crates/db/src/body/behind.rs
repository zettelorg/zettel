//! What a server that stopped has left undone.

use zettel_api::PageId;

use super::BodyRef;
use crate::stub::not_built;
use crate::{Db, DbError};

/// A page that something has to be done for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Behind {
    pub body: BodyRef,
    pub needs: Needs,
}

/// What is missing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Needs {
    /// The projection is not of the last entry, or by another version.
    Settling,
    /// Text that was deleted unseen has to go back on the page, which takes a room. That one settles too.
    Room,
}

impl Db {
    /// Pages that are not settled, by their ids after `after`, up to `limit` of them. Not those that are
    /// damaged.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn bodies_behind(
        &self,
        _after: Option<PageId>,
        _limit: u32,
    ) -> Result<Vec<Behind>, DbError> {
        not_built()
    }
}
