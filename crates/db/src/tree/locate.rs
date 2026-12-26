//! Finding a page for somebody, with what they may do with it. [`PageAccess`] is for reading; to change
//! something, see `locked.rs`.

use anyhow::anyhow;
use sqlx::{FromRow, PgExecutor};
use uuid::Uuid;
use zettel_api::{AccessLevel, AccessListId, ApiErrorCode, PageId, Placement, SpaceId};

use crate::access::{PageList, as_reader, readable_cte};
use crate::codec::decode;
use crate::{Db, DbError, Refusal, Scope};

impl Refusal {
    /// For a page that does not exist, one in another workspace and one the caller cannot see: they must
    /// not be told apart.
    pub const NO_PAGE: Self = Self::new(ApiErrorCode::NotFound, "no such page");

    /// The same for a space.
    pub const NO_SPACE: Self = Self::new(ApiErrorCode::NotFound, "no such space");

    /// For someone who can see a page or a space, but may not do this with it.
    pub const LEVEL_TOO_LOW: Self =
        Self::new(ApiErrorCode::Forbidden, "your access does not allow this");

    pub const PAGE_TRASHED: Self =
        Self::new(ApiErrorCode::PageTrashed, "this page is in the trash");

    pub const NOT_IN_TRASH: Self =
        Self::new(ApiErrorCode::Conflict, "this page is not in the trash");
}

/// A page as its reader finds it, if they do.
const PAGE: &str = concat!(
    readable_cte!(),
    "SELECT p.space_id, p.parent_id, p.access_list_id, own.id AS own_list, own.inherits_from,
            p.trash_root_id, r.level, space_list.id IS NOT NULL AS space_is_readable,
            above_list.id IS NOT NULL AS parent_is_readable
       FROM pages p JOIN readable r ON r.id = p.access_list_id
       LEFT JOIN access_lists own ON own.workspace_id = $1 AND own.page_id = p.id
       LEFT JOIN access_lists dl
         ON dl.workspace_id = $1 AND dl.space_id = p.space_id AND dl.page_id IS NULL
       LEFT JOIN readable space_list ON space_list.id = dl.id
       LEFT JOIN pages above ON above.workspace_id = $1 AND above.id = p.parent_id
       LEFT JOIN readable above_list ON above_list.id = above.access_list_id
      WHERE p.workspace_id = $1 AND p.id = $5"
);

#[derive(FromRow)]
pub(super) struct PageRow {
    pub(super) space_id: Uuid,
    pub(super) parent_id: Option<Uuid>,
    access_list_id: Uuid,
    own_list: Option<Uuid>,
    inherits_from: Option<Uuid>,
    trash_root_id: Option<Uuid>,
    level: i16,
    space_is_readable: bool,
    parent_is_readable: bool,
}

impl PageRow {
    pub(super) fn list(&self) -> Result<PageList, DbError> {
        let effective = AccessListId(self.access_list_id);
        let list = match (self.own_list.map(AccessListId), self.inherits_from) {
            (None, _) => PageList::Inherited(effective),
            (Some(own), Some(parent)) => PageList::Extended {
                own,
                parent: AccessListId(parent),
            },
            (Some(own), None) => PageList::Restricted(own),
        };
        if list.effective() == effective {
            Ok(list)
        } else {
            // The level is the one on the other list, so it says nothing about this page.
            Err(DbError::Internal(anyhow!(
                "a page does not use its own access list"
            )))
        }
    }

    /// The page that was put in the trash, and took this one along unless it is this one. `None` for a
    /// page that is not in the trash. The reader may not be allowed to see it.
    pub(super) fn trash_root(&self) -> Option<PageId> {
        self.trash_root_id.map(PageId)
    }

    fn place(&self) -> PagePlace {
        match self.trash_root() {
            None => PagePlace::Live,
            Some(_) => PagePlace::InTrash,
        }
    }
}

/// Where a page is, without naming a parent that its reader may not see.
pub(super) fn placement(parent: Option<Uuid>, parent_is_readable: bool) -> Placement {
    match parent {
        None => Placement::Root,
        Some(parent) if parent_is_readable => Placement::Child {
            parent_id: PageId(parent),
        },
        Some(_) => Placement::Detached,
    }
}

/// The row of `page`, and the caller's level on it, if that is `need` or more.
pub(super) async fn locate(
    conn: impl PgExecutor<'_>,
    scope: &Scope,
    page: PageId,
    need: AccessLevel,
) -> Result<(PageRow, AccessLevel), DbError> {
    let found = as_reader::<PageRow>(PAGE, scope).bind(page.0);
    let row = found.fetch_optional(conn).await?.ok_or(Refusal::NO_PAGE)?;
    let level = at_least(need, row.level)?;
    Ok((row, level))
}

pub(super) fn at_least(need: AccessLevel, stored: i16) -> Result<AccessLevel, DbError> {
    let level: AccessLevel = decode(stored)?;
    if level < need {
        return Err(Refusal::LEVEL_TOO_LOW.into());
    }
    Ok(level)
}

/// Whether a page is in the trash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PagePlace {
    Live,
    InTrash,
}

/// Proof that one reader can see a page. For reading only: it was made without the lock, so the
/// access it stands for may be gone.
///
/// It holds the reader's [`Scope`], so what takes one takes no `Scope` beside it, which could be
/// somebody else's. Where the page is, it tells only as far as the reader may know.
///
/// Only [`Db::page_access`] makes one. The first of these two compiles, so nothing but the private
/// fields can be what is wrong with the second.
///
/// ```
/// # use zettel_api::PageId;
/// # use zettel_db::PageAccess;
/// fn which(mine: &PageAccess) -> PageId {
///     mine.page_id()
/// }
/// ```
///
/// ```compile_fail,E0451
/// # use zettel_api::PageId;
/// # use zettel_db::PageAccess;
/// fn forge(mine: PageAccess, other: PageId) -> PageAccess {
///     PageAccess { page_id: other, ..mine }
/// }
/// ```
#[derive(Debug, Clone)]
pub struct PageAccess {
    scope: Scope,
    page_id: PageId,
    space_id: Option<SpaceId>,
    placement: Placement,
    list: PageList,
    level: AccessLevel,
    place: PagePlace,
}

impl PageAccess {
    /// The reader.
    #[must_use]
    pub fn scope(&self) -> &Scope {
        &self.scope
    }

    #[must_use]
    pub fn page_id(&self) -> PageId {
        self.page_id
    }

    /// `None` if the reader may not open the space.
    #[must_use]
    pub fn space_id(&self) -> Option<SpaceId> {
        self.space_id
    }

    /// Where the page is. Does not name a parent that the reader may not see.
    #[must_use]
    pub fn placement(&self) -> Placement {
        self.placement
    }

    /// Not to be sent: the list above may belong to something that the reader may not see.
    #[must_use]
    pub fn list(&self) -> PageList {
        self.list
    }

    #[must_use]
    pub fn level(&self) -> AccessLevel {
        self.level
    }

    #[must_use]
    pub fn place(&self) -> PagePlace {
        self.place
    }
}

impl Db {
    /// Lets a caller at a page, live or in the trash, if they have `need` or more on it.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_PAGE`] if there is no such page or the caller cannot see it, and
    /// [`Refusal::LEVEL_TOO_LOW`]. Otherwise fails if the query fails.
    pub async fn page_access(
        &self,
        scope: &Scope,
        page: PageId,
        need: AccessLevel,
    ) -> Result<PageAccess, DbError> {
        let (row, level) = locate(&self.pool, scope, page, need).await?;
        Ok(PageAccess {
            scope: scope.clone(),
            page_id: page,
            space_id: row.space_is_readable.then_some(SpaceId(row.space_id)),
            placement: placement(row.parent_id, row.parent_is_readable),
            list: row.list()?,
            level,
            place: row.place(),
        })
    }
}
