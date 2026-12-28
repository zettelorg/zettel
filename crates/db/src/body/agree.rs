//! Whether somebody may change what is on a page, asked before the change goes to the page's room.
//!
//! A room saves the text of several people together, and none of it may be thrown away because of what one of
//! them was not to do. So this is not the transaction that stores the change. Between the two somebody may be
//! let in, or lose their access, for as long as a save takes.

use zettel_api::{AccessLevel, PageId, Timestamp};
use zettel_doc::blocks::Extent;

use crate::write::retry;
use crate::{Db, DbError, PageAccess, PagePlace, Refusal, Scope};

/// What is about to happen to the text of a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextChange {
    /// Something is added at the end. Everything that is there stays as it is.
    Append,
    /// This much of it is changed.
    Rewrite(Extent),
    /// It becomes what it was then again, which changes this much.
    Restore(Timestamp, Extent),
    /// It cannot be read any more, and begins again.
    BeginAgain(Beginning),
}

/// What a page begins again with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Beginning {
    Empty,
    /// What was on it then.
    AsItWas(Timestamp),
}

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

    /// Asks once more, right before the change: whether the caller still may, and whoever has to approve what a
    /// program does. This changes nothing, and nothing is written down as done.
    ///
    /// # Errors
    ///
    /// As for [`Db::text_to_change`], and [`Refusal::NOT_APPROVED`].
    pub async fn agree_to_text(
        &self,
        page: &PageAccess,
        change: TextChange,
    ) -> Result<(), DbError> {
        if page.scope().needs_approval() {
            retry(|| self.ask_about_text(page, change)).await
        } else {
            let again = self.text_to_change(page.scope(), page.page_id());
            again.await.map(drop)
        }
    }

    /// Beforehand: the change that has the name comes after this, and may be lost.
    async fn ask_about_text(&self, page: &PageAccess, change: TextChange) -> Result<(), DbError> {
        let mut tx = self.write_in(&page.scope().beforehand()).await?;
        let live = tx.live_page(page.page_id(), AccessLevel::Edit).await?;
        tx.only_asks();
        tx.tell_text(&live, change).await?;
        tx.commit().await
    }
}
