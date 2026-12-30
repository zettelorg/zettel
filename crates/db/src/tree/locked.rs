//! Pages and spaces to change: found with the workspace's lock held, and good for that transaction.
//!
//! Each type here is the proof of it. They cannot be cloned, only [`WorkspaceTx`] and this folder make
//! one, and each knows its transaction.

use anyhow::anyhow;
use sqlx::{FromRow, PgExecutor};
use uuid::Uuid;
use zettel_api::{AccessLevel, AccessListId, PageId, ParentRef, SpaceId, SpaceKind};

use super::locate::{PageRow, at_least, judged, locate, locate_all};
use crate::access::{PageList, as_reader, readable_cte};
use crate::codec::space_kind;
use crate::one_of_several::all_or_none;
use crate::write::{TxId, WorkspaceTx};
use crate::{DbError, Named, Refusal, Scope};

/// A space as its reader finds it, if they do.
const SPACE: &str = concat!(
    readable_cte!(among "SELECT id FROM access_lists WHERE workspace_id = $1 AND space_id = $5 AND page_id IS NULL"),
    "SELECT s.kind, s.owner_id, dl.id AS access_list_id, r.level
       FROM spaces s
       JOIN access_lists dl ON dl.workspace_id = $1 AND dl.space_id = s.id AND dl.page_id IS NULL
       JOIN readable r ON r.id = dl.id
      WHERE s.workspace_id = $1 AND s.id = $5"
);

#[derive(FromRow)]
struct SpaceRow {
    kind: String,
    owner_id: Option<Uuid>,
    access_list_id: Uuid,
    level: i16,
}

/// The row of `space`, and the caller's level on it, if that is `need` or more.
async fn find_space(
    conn: impl PgExecutor<'_>,
    scope: &Scope,
    space: SpaceId,
    need: AccessLevel,
) -> Result<(SpaceRow, AccessLevel), DbError> {
    let found = as_reader::<SpaceRow>(SPACE, scope).bind(space.0);
    let row = found.fetch_optional(conn).await?.ok_or(Refusal::NO_SPACE)?;
    let level = at_least(scope, need, row.level)?;
    Ok((row, level))
}

/// The same for a page that is not in the trash.
async fn find_live_page(
    conn: impl PgExecutor<'_>,
    scope: &Scope,
    page: PageId,
    need: AccessLevel,
) -> Result<(PageRow, AccessLevel), DbError> {
    not_trashed(locate(conn, scope, page, need).await?)
}

fn not_trashed(found: (PageRow, AccessLevel)) -> Result<(PageRow, AccessLevel), DbError> {
    match found.0.trash_root() {
        None => Ok(found),
        Some(_) => Err(Refusal::PAGE_TRASHED.into()),
    }
}

/// Whether the caller finds a place for a page there now, by the same questions as `WorkspaceTx::container`. It is
/// no proof for whoever puts one there, because it needs no lock: the answer may be another one by then.
///
/// # Errors
///
/// As for `WorkspaceTx::container`.
pub(super) async fn finds_container(
    conn: impl PgExecutor<'_>,
    scope: &Scope,
    parent: ParentRef,
    need: AccessLevel,
) -> Result<(), DbError> {
    match parent {
        ParentRef::Space { space_id } => find_space(conn, scope, space_id, need).await.map(drop),
        ParentRef::Page { page_id } => find_live_page(conn, scope, page_id, need).await.map(drop),
    }
}

fn same_transaction(read_in: TxId, tx: &WorkspaceTx) -> Result<(), DbError> {
    if read_in == tx.id() {
        Ok(())
    } else {
        Err(DbError::Internal(anyhow!(
            "a page or space was read in another transaction than the one that changes it"
        )))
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
/// Only `WorkspaceTx::live_page`, `WorkspaceTx::live_pages` and `PageInTrash::restore_all` make one.
#[derive(Debug)]
pub struct LivePage {
    pub(super) read_in: TxId,
    pub(super) page_id: PageId,
    pub(super) space_id: SpaceId,
    pub(super) parent_id: Option<PageId>,
    pub(super) list: PageList,
    pub(super) level: AccessLevel,
}

impl LivePage {
    fn read(read_in: TxId, page: PageId, found: (PageRow, AccessLevel)) -> Result<Self, DbError> {
        let (row, level) = not_trashed(found)?;
        Ok(Self {
            read_in,
            page_id: page,
            space_id: SpaceId(row.space_id),
            parent_id: row.parent_id.map(PageId),
            list: row.list()?,
            level,
        })
    }

    /// Whoever changes something by it asks this first.
    ///
    /// # Errors
    ///
    /// [`DbError::Internal`] if it was read in another transaction, so that it may be wrong by now.
    pub(crate) fn belongs_to(&self, tx: &WorkspaceTx) -> Result<(), DbError> {
        same_transaction(self.read_in, tx)
    }

    #[must_use]
    pub(crate) fn page_id(&self) -> PageId {
        self.page_id
    }

    #[must_use]
    pub(crate) fn space_id(&self) -> SpaceId {
        self.space_id
    }

    #[must_use]
    pub(crate) fn parent_id(&self) -> Option<PageId> {
        self.parent_id
    }

    #[must_use]
    pub(crate) fn list(&self) -> PageList {
        self.list
    }

    /// What the caller could do with the page when it was read.
    #[must_use]
    pub(crate) fn level(&self) -> AccessLevel {
        self.level
    }
}

/// A page in the trash, read after the workspace's lock was taken. See [`LivePage`].
///
/// Only `WorkspaceTx::page_in_trash` and `WorkspaceTx::pages_in_trash` make one.
#[derive(Debug)]
pub struct PageInTrash {
    pub(super) read_in: TxId,
    pub(super) page_id: PageId,
    pub(super) space_id: SpaceId,
    pub(super) parent_id: Option<PageId>,
    pub(super) list: PageList,
    pub(super) level: AccessLevel,
    pub(super) root: PageId,
}

impl PageInTrash {
    fn read(
        read_in: TxId,
        page: PageId,
        (row, level): (PageRow, AccessLevel),
    ) -> Result<Self, DbError> {
        let root = row.trash_root().ok_or(Refusal::NOT_IN_TRASH)?;
        Ok(Self {
            read_in,
            page_id: page,
            space_id: SpaceId(row.space_id),
            parent_id: row.parent_id.map(PageId),
            list: row.list()?,
            level,
            root,
        })
    }

    /// Whoever changes something by it asks this first.
    ///
    /// # Errors
    ///
    /// [`DbError::Internal`] if it was read in another transaction, so that it may be wrong by now.
    pub(crate) fn belongs_to(&self, tx: &WorkspaceTx) -> Result<(), DbError> {
        same_transaction(self.read_in, tx)
    }

    #[must_use]
    pub(crate) fn page_id(&self) -> PageId {
        self.page_id
    }

    #[must_use]
    pub(crate) fn space_id(&self) -> SpaceId {
        self.space_id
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
    pub(crate) fn root(&self) -> PageId {
        self.root
    }
}

/// A space, read after the workspace's lock was taken. See [`LivePage`].
///
/// Only `WorkspaceTx::space` makes one.
#[derive(Debug)]
pub struct LockedSpace {
    read_in: TxId,
    space_id: SpaceId,
    kind: SpaceKind,
    access_list_id: AccessListId,
    level: AccessLevel,
}

impl LockedSpace {
    /// Whoever changes something by it asks this first.
    ///
    /// # Errors
    ///
    /// [`DbError::Internal`] if it was read in another transaction, so that it may be wrong by now.
    pub fn belongs_to(&self, tx: &WorkspaceTx) -> Result<(), DbError> {
        same_transaction(self.read_in, tx)
    }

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
/// lock was taken; see [`LivePage`]. It does not say which access list applies there:
/// `access::list_in` does, when a page is put there.
///
/// Only `WorkspaceTx::container` makes one.
#[derive(Debug)]
pub struct Container {
    read_in: TxId,
    space_id: SpaceId,
    parent_id: Option<PageId>,
    level: AccessLevel,
}

impl Container {
    /// Whoever changes something by it asks this first.
    ///
    /// # Errors
    ///
    /// [`DbError::Internal`] if it was read in another transaction, so that it may be wrong by now.
    pub(crate) fn belongs_to(&self, tx: &WorkspaceTx) -> Result<(), DbError> {
        same_transaction(self.read_in, tx)
    }

    #[must_use]
    pub(crate) fn space_id(&self) -> SpaceId {
        self.space_id
    }

    /// `None` at the top of the space.
    #[must_use]
    pub(crate) fn parent_id(&self) -> Option<PageId> {
        self.parent_id
    }

    /// What the caller could do here when it was found, and so with a page that is put here and has no list of its own.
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
    pub(crate) async fn live_page(
        &mut self,
        page: PageId,
        need: AccessLevel,
    ) -> Result<LivePage, DbError> {
        let found = self.locate(page, need).await?;
        LivePage::read(self.id(), page, found)
    }

    /// Several pages to change, in the order in which they are named.
    ///
    /// # Errors
    ///
    /// As for [`WorkspaceTx::live_page`], about all of the pages for which it is so.
    pub(crate) async fn live_pages(
        &mut self,
        pages: &[PageId],
        need: AccessLevel,
    ) -> Result<Vec<LivePage>, DbError> {
        self.read_all(pages, need, LivePage::read).await
    }

    /// The same for pages to restore.
    ///
    /// # Errors
    ///
    /// As for [`WorkspaceTx::page_in_trash`], about all of the pages for which it is so.
    pub(crate) async fn pages_in_trash(
        &mut self,
        pages: &[PageId],
        need: AccessLevel,
    ) -> Result<Vec<PageInTrash>, DbError> {
        self.read_all(pages, need, PageInTrash::read).await
    }

    /// One question for all of them: nobody can write in the workspace meanwhile.
    async fn read_all<T>(
        &mut self,
        pages: &[PageId],
        need: AccessLevel,
        read: fn(TxId, PageId, (PageRow, AccessLevel)) -> Result<T, DbError>,
    ) -> Result<Vec<T>, DbError> {
        let scope = self.scope().clone();
        let mut found = locate_all(self.conn(), &scope, pages).await?;
        let read_in = self.id();
        let each = pages.iter().map(|page| (*page, *page));
        all_or_none(each, Named::Unfit, |page| {
            read(read_in, page, judged(&scope, found.remove(&page), need)?)
        })
    }

    /// A page to restore or to delete.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_PAGE`], [`Refusal::LEVEL_TOO_LOW`], or [`Refusal::NOT_IN_TRASH`]. Otherwise fails
    /// if the query fails.
    pub(crate) async fn page_in_trash(
        &mut self,
        page: PageId,
        need: AccessLevel,
    ) -> Result<PageInTrash, DbError> {
        let found = self.locate(page, need).await?;
        PageInTrash::read(self.id(), page, found)
    }

    /// Makes sure that the caller can see a page, live or in the trash. For what they keep about it for
    /// themselves; to change the page, ask for a [`LivePage`].
    pub(crate) async fn reads_page(&mut self, page: PageId) -> Result<(), DbError> {
        self.locate(page, AccessLevel::View).await.map(drop)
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
    pub(crate) async fn space(
        &mut self,
        space: SpaceId,
        need: AccessLevel,
    ) -> Result<LockedSpace, DbError> {
        let scope = self.scope().clone();
        let (row, level) = find_space(self.conn(), &scope, space, need).await?;
        Ok(LockedSpace {
            read_in: self.id(),
            space_id: space,
            kind: space_kind(&row.kind, row.owner_id)?,
            access_list_id: AccessListId(row.access_list_id),
            level,
        })
    }

    /// Where to put a page.
    ///
    /// # Errors
    ///
    /// As for [`WorkspaceTx::space`] or [`WorkspaceTx::live_page`].
    pub(crate) async fn container(
        &mut self,
        parent: ParentRef,
        need: AccessLevel,
    ) -> Result<Container, DbError> {
        match parent {
            ParentRef::Space { space_id } => {
                let space = self.space(space_id, need).await?;
                Ok(Container {
                    read_in: self.id(),
                    space_id: space.space_id,
                    parent_id: None,
                    level: space.level,
                })
            }
            ParentRef::Page { page_id } => {
                let page = self.live_page(page_id, need).await?;
                Ok(Container {
                    read_in: self.id(),
                    space_id: page.space_id,
                    parent_id: Some(page.page_id),
                    level: page.level,
                })
            }
        }
    }
}

#[cfg(test)]
#[path = "locked_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "confined_tests.rs"]
mod confined_tests;
