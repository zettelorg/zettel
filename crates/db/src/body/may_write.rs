//! Whether somebody may change what is on a page, asked before the change goes to the page's room.
//!
//! A room saves the text of several people together, and none of it may be thrown away because of what one of
//! them was not to do. So this is not the transaction that stores the change. Between the two somebody may be
//! let in, or lose their access, for as long as a save takes.

use zettel_api::{AccessLevel, PageId};

use crate::{Db, DbError, PageAccess, PagePlace, Refusal, Scope};

impl Db {
    /// Lets a caller at a page whose text they want to change.
    ///
    /// # Errors
    ///
    /// As for [`Db::page_access`], where the caller needs `edit`; [`Refusal::PAGE_TRASHED`]; and
    /// [`Refusal::TOKEN_TOO_WEAK`] for a program that may only read.
    pub async fn text_to_change(&self, scope: &Scope, page: PageId) -> Result<PageAccess, DbError> {
        self.page_to_write(scope, page, AccessLevel::Edit).await
    }

    /// Lets a caller at a live page that they want to change something about, if they have `need` on it.
    pub(crate) async fn page_to_write(
        &self,
        scope: &Scope,
        page: PageId,
        need: AccessLevel,
    ) -> Result<PageAccess, DbError> {
        scope.may_write()?;
        let access = self.page_access(scope, page, need).await?;
        match access.place() {
            PagePlace::Live => Ok(access),
            PagePlace::InTrash => Err(Refusal::PAGE_TRASHED.into()),
        }
    }

    /// Asks once more, right before the change, whether the caller still may: the page had to be read.
    ///
    /// # Errors
    ///
    /// As for [`Db::text_to_change`].
    pub async fn may_still_write(&self, page: &PageAccess) -> Result<(), DbError> {
        let again = self.text_to_change(page.scope(), page.page_id());
        again.await.map(drop)
    }
}
