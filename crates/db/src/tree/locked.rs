//! Pages and spaces to change: found with the workspace's lock held, and good for that transaction.
//!
//! Each type here is the proof of it. They cannot be cloned, and nothing but [`WorkspaceTx`] makes one.

use anyhow::anyhow;
use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{AccessLevel, AccessListId, PageId, ParentRef, SpaceId, SpaceKind, UserId};

use super::locate::{PagePlace, PageRow, at_least, locate};
use crate::access::{PageList, as_reader, readable_cte};
use crate::write::WorkspaceTx;
use crate::{DbError, Refusal};

/// A space as its reader finds it, if they do.
const SPACE: &str = concat!(
    readable_cte!(),
    "SELECT s.kind, s.owner_id, dl.id AS access_list_id, r.level
       FROM spaces s
       JOIN access_lists dl ON dl.workspace_id = $1 AND dl.space_id = s.id AND dl.page_id IS NULL
       JOIN readable r ON r.id = dl.id
      WHERE s.workspace_id = $1 AND s.id = $4"
);

#[derive(FromRow)]
struct SpaceRow {
    kind: String,
    owner_id: Option<Uuid>,
    access_list_id: Uuid,
    level: i16,
}

/// From the two columns that say it.
pub(crate) fn space_kind(kind: &str, owner: Option<Uuid>) -> Result<SpaceKind, DbError> {
    match kind {
        "team" => Ok(SpaceKind::Team),
        "private" => Ok(SpaceKind::Private {
            owner: owner.map(UserId),
        }),
        _ => Err(DbError::Internal(anyhow!(
            "{kind:?} is not a kind of space"
        ))),
    }
}

/// A page that is not in the trash, read after the workspace's lock was taken.
///
/// Every helper that changes a live page takes one of these and keeps it right: its list, its parent
/// and its space. The level is the one the caller had when the page was read, and is **not** kept
/// right. So decide everything first, and then change; after a change of list, nothing is decided.
///
/// Its ids are not to be sent: the caller may not be allowed to see the space or the parent.
///
/// Only `WorkspaceTx::live_page` and `PageInTrash::restore` make one:
///
/// ```compile_fail,E0451
/// # use zettel_api::PageId;
/// # use zettel_db::tree::LivePage;
/// fn forge(mine: LivePage, other: PageId) -> LivePage {
///     LivePage { page_id: other, ..mine }
/// }
/// ```
#[derive(Debug)]
pub struct LivePage {
    pub(super) page_id: PageId,
    pub(super) space_id: SpaceId,
    pub(super) parent_id: Option<PageId>,
    pub(super) list: PageList,
    pub(super) level: AccessLevel,
}

impl LivePage {
    #[must_use]
    pub fn page_id(&self) -> PageId {
        self.page_id
    }

    #[must_use]
    pub fn space_id(&self) -> SpaceId {
        self.space_id
    }

    #[must_use]
    pub fn parent_id(&self) -> Option<PageId> {
        self.parent_id
    }

    #[must_use]
    pub fn list(&self) -> PageList {
        self.list
    }

    /// What the caller could do with the page when it was read.
    #[must_use]
    pub fn level(&self) -> AccessLevel {
        self.level
    }
}

/// A page in the trash, read after the workspace's lock was taken. See [`LivePage`].
///
/// Only `WorkspaceTx::page_in_trash` makes one:
///
/// ```compile_fail,E0451
/// # use zettel_api::PageId;
/// # use zettel_db::tree::PageInTrash;
/// fn forge(mine: PageInTrash, other: PageId) -> PageInTrash {
///     PageInTrash { page_id: other, ..mine }
/// }
/// ```
#[derive(Debug)]
pub struct PageInTrash {
    pub(super) page_id: PageId,
    pub(super) space_id: SpaceId,
    pub(super) parent_id: Option<PageId>,
    pub(super) list: PageList,
    pub(super) level: AccessLevel,
    pub(super) root: PageId,
}

impl PageInTrash {
    #[must_use]
    pub fn page_id(&self) -> PageId {
        self.page_id
    }

    #[must_use]
    pub fn space_id(&self) -> SpaceId {
        self.space_id
    }

    #[must_use]
    pub fn parent_id(&self) -> Option<PageId> {
        self.parent_id
    }

    #[must_use]
    pub fn list(&self) -> PageList {
        self.list
    }

    /// What the caller could do with the page when it was read.
    #[must_use]
    pub fn level(&self) -> AccessLevel {
        self.level
    }

    /// The page that was put in the trash: this one, or one above that took it along.
    #[must_use]
    pub fn root(&self) -> PageId {
        self.root
    }
}

/// A space, read after the workspace's lock was taken. See [`LivePage`].
///
/// Only `WorkspaceTx::space` makes one:
///
/// ```compile_fail,E0451
/// # use zettel_api::SpaceId;
/// # use zettel_db::tree::LockedSpace;
/// fn forge(mine: LockedSpace, other: SpaceId) -> LockedSpace {
///     LockedSpace { space_id: other, ..mine }
/// }
/// ```
#[derive(Debug)]
pub struct LockedSpace {
    space_id: SpaceId,
    kind: SpaceKind,
    access_list_id: AccessListId,
    level: AccessLevel,
}

impl LockedSpace {
    #[must_use]
    pub fn space_id(&self) -> SpaceId {
        self.space_id
    }

    #[must_use]
    pub fn kind(&self) -> SpaceKind {
        self.kind
    }

    /// Its default list: the one of every page in it that has none of its own on the way up.
    #[must_use]
    pub fn access_list_id(&self) -> AccessListId {
        self.access_list_id
    }

    /// What the caller could do in the space when it was read.
    #[must_use]
    pub fn level(&self) -> AccessLevel {
        self.level
    }
}

/// Where a page can be put: a space, or a page that is not in the trash. Read after the workspace's
/// lock was taken; see [`LivePage`].
///
/// Only `WorkspaceTx::container` makes one:
///
/// ```compile_fail,E0451
/// # use zettel_api::SpaceId;
/// # use zettel_db::tree::Container;
/// fn forge(mine: Container, other: SpaceId) -> Container {
///     Container { space_id: other, ..mine }
/// }
/// ```
#[derive(Debug)]
pub struct Container {
    space_id: SpaceId,
    parent_id: Option<PageId>,
    access_list_id: AccessListId,
    level: AccessLevel,
}

impl Container {
    #[must_use]
    pub fn space_id(&self) -> SpaceId {
        self.space_id
    }

    /// `None` at the top of the space.
    #[must_use]
    pub fn parent_id(&self) -> Option<PageId> {
        self.parent_id
    }

    /// The list of a page that is put here and has none of its own.
    #[must_use]
    pub fn access_list_id(&self) -> AccessListId {
        self.access_list_id
    }

    /// What the caller can do here, and so with a page that is put here and has no list of its own.
    #[must_use]
    pub fn level(&self) -> AccessLevel {
        self.level
    }
}

/// These all ask for the one whose transaction it is, as they may do now.
impl WorkspaceTx {
    /// A page to change.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_PAGE`], [`Refusal::LEVEL_TOO_LOW`], or [`Refusal::PAGE_TRASHED`]. Otherwise fails
    /// if the query fails.
    pub async fn live_page(
        &mut self,
        page: PageId,
        need: AccessLevel,
    ) -> Result<LivePage, DbError> {
        let (row, level) = self.locate(page, need).await?;
        match row.place() {
            PagePlace::Live => Ok(LivePage {
                page_id: page,
                space_id: SpaceId(row.space_id),
                parent_id: row.parent_id.map(PageId),
                list: row.list()?,
                level,
            }),
            PagePlace::InTrash { .. } => Err(Refusal::PAGE_TRASHED.into()),
        }
    }

    /// A page to restore or to delete.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_PAGE`], [`Refusal::LEVEL_TOO_LOW`], or [`Refusal::NOT_IN_TRASH`]. Otherwise fails
    /// if the query fails.
    pub async fn page_in_trash(
        &mut self,
        page: PageId,
        need: AccessLevel,
    ) -> Result<PageInTrash, DbError> {
        let (row, level) = self.locate(page, need).await?;
        match row.place() {
            PagePlace::InTrash { root } => Ok(PageInTrash {
                page_id: page,
                space_id: SpaceId(row.space_id),
                parent_id: row.parent_id.map(PageId),
                list: row.list()?,
                level,
                root,
            }),
            PagePlace::Live => Err(Refusal::NOT_IN_TRASH.into()),
        }
    }

    async fn locate(
        &mut self,
        page: PageId,
        need: AccessLevel,
    ) -> Result<(PageRow, AccessLevel), DbError> {
        let scope = self.scope().clone();
        locate(self.conn(), &scope, page, need).await
    }

    /// A space to change.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_SPACE`] or [`Refusal::LEVEL_TOO_LOW`]. Otherwise fails if the query fails.
    pub async fn space(
        &mut self,
        space: SpaceId,
        need: AccessLevel,
    ) -> Result<LockedSpace, DbError> {
        let found = as_reader::<SpaceRow>(SPACE, self.scope()).bind(space.0);
        let row = found.fetch_optional(self.conn()).await?;
        let row = row.ok_or(Refusal::NO_SPACE)?;
        Ok(LockedSpace {
            space_id: space,
            kind: space_kind(&row.kind, row.owner_id)?,
            access_list_id: AccessListId(row.access_list_id),
            level: at_least(need, row.level)?,
        })
    }

    /// Where to put a page.
    ///
    /// # Errors
    ///
    /// As for [`WorkspaceTx::space`] or [`WorkspaceTx::live_page`].
    pub async fn container(
        &mut self,
        parent: ParentRef,
        need: AccessLevel,
    ) -> Result<Container, DbError> {
        match parent {
            ParentRef::Space { space_id } => {
                let space = self.space(space_id, need).await?;
                Ok(Container {
                    space_id: space.space_id,
                    parent_id: None,
                    access_list_id: space.access_list_id,
                    level: space.level,
                })
            }
            ParentRef::Page { page_id } => {
                let page = self.live_page(page_id, need).await?;
                Ok(Container {
                    space_id: page.space_id,
                    parent_id: Some(page.page_id),
                    access_list_id: page.list.effective(),
                    level: page.level,
                })
            }
        }
    }
}

#[cfg(test)]
#[path = "locked_tests.rs"]
mod tests;
