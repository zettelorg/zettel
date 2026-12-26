//! Making and changing tags, and putting them on pages.
//!
//! Search has the ids of the tags of each page, so whoever changes which pages have a tag calls
//! [`touch_search`](crate::search::touch_search) for them in the same transaction. A new name or colour
//! changes nothing there.

use zettel_api::{NewTag, PageId, Tag, TagEdit, TagId, TagName};

use crate::stub::not_built;
use crate::write::WorkspaceTx;
use crate::{Db, DbError, Scope};

/// The tags with these names, in their order. Makes those that are not there yet.
///
/// # Errors
///
/// Fails if a query fails.
pub async fn ensure_tags(_tx: &mut WorkspaceTx, _names: &[TagName]) -> Result<Vec<TagId>, DbError> {
    not_built()
}

impl Db {
    /// Makes a tag, for members who are no guests.
    ///
    /// # Errors
    ///
    /// [`Constraint::TagNameTaken`](crate::Constraint::TagNameTaken), and as for `Db::write_in`. Otherwise
    /// fails if a query fails.
    pub async fn create_tag(&self, _scope: &Scope, _new: &NewTag) -> Result<Tag, DbError> {
        not_built()
    }

    /// Gives a tag another name or colour, for members who are no guests.
    ///
    /// # Errors
    ///
    /// `not_found`, and as for [`Db::create_tag`].
    pub async fn edit_tag(
        &self,
        _scope: &Scope,
        _tag: TagId,
        _edit: &TagEdit,
    ) -> Result<Tag, DbError> {
        not_built()
    }

    /// Deletes a tag and takes it off every page, for admins. Whoever deletes one twice is not told.
    ///
    /// # Errors
    ///
    /// As for `Db::write_in`. Otherwise fails if a query fails.
    pub async fn delete_tag(&self, _scope: &Scope, _tag: TagId) -> Result<(), DbError> {
        not_built()
    }

    /// Puts a tag on a page, unless it is there.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `edit`, and
    /// [`Constraint::TagUnknown`](crate::Constraint::TagUnknown). Otherwise fails if a query fails.
    pub async fn tag_page(
        &self,
        _scope: &Scope,
        _page: PageId,
        _tag: TagId,
    ) -> Result<(), DbError> {
        not_built()
    }

    /// Takes a tag off a page, if it is there.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `edit`. Otherwise fails if a query fails.
    pub async fn untag_page(
        &self,
        _scope: &Scope,
        _page: PageId,
        _tag: TagId,
    ) -> Result<(), DbError> {
        not_built()
    }
}
