//! Which tags there are, and on which pages.

use zettel_api::{PageId, PageList, Tag, TagId};

use crate::stub::not_built;
use crate::{Db, DbError, PageAccess, Scope};

impl Db {
    /// The tags of the workspace, by name. A guest, and a program for one space, get those that are on a page
    /// they can read.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn tags(&self, _scope: &Scope) -> Result<Vec<Tag>, DbError> {
        not_built()
    }

    /// The live pages with a tag that the caller can see, by id: the first 100, or those that follow `after`.
    ///
    /// # Errors
    ///
    /// `not_found` for a tag that does not exist, and for one that [`Db::tags`] does not give the caller: the
    /// two must not be told apart. Otherwise fails if the query fails.
    pub async fn tagged_pages(
        &self,
        _scope: &Scope,
        _tag: TagId,
        _after: Option<PageId>,
    ) -> Result<PageList, DbError> {
        not_built()
    }

    /// The tags on a page, by name.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn tags_on_page(&self, _page: &PageAccess) -> Result<Vec<TagId>, DbError> {
        not_built()
    }
}
